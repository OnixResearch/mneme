import { readdir, readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { auditOptionalChange, directoryEntries, loadOptionalPlanning } from './experiments.mjs';
import { expectedCapabilities } from './required-capabilities.mjs';
import { CORE_CRATES } from './verify-core-dependency.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const errors = [];
const relative = (file) => path.relative(root, file).split(path.sep).join('/');
const fail = (message) => errors.push(message);
const read = (file) => readFile(path.join(root, file), 'utf8');
const exists = async (file) => {
  try { return await stat(file); }
  catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
};

async function walk(dir) {
  const result = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    // `.lake` holds Lake-fetched packages and `vendor` the pinned Rats source;
    // both are external, generated or git-ignored trees, not this repository's
    // documentation.
    if (['.git', 'node_modules', '.runtime', '.local', '.mneme-loop', 'target', '.direnv', 'coverage', 'result', '.lake', 'vendor'].includes(entry.name)
      || entry.name.startsWith('result-')) continue;
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) result.push(...await walk(file));
    else if (entry.isFile()) result.push(file);
  }
  return result;
}

function withoutFences(text) {
  const lines = text.split(/\r?\n/);
  let fence = null;
  return lines.map((line) => {
    const match = line.match(/^\s*(`{3,}|~{3,})/);
    if (match) {
      if (!fence) fence = match[1];
      else if (match[1][0] === fence[0] && match[1].length >= fence.length) fence = null;
      return '';
    }
    return fence ? '' : line;
  }).join('\n');
}

// GitHub derives a heading anchor from the heading's rendered text, so the
// inline Markdown must be rendered first: code spans keep their contents,
// links and images keep their label, and only `*`, `_` and `~` runs that
// delimit (strong) emphasis or strikethrough disappear.
const asciiPunctuation = /[!-/:-@[-`{-~]/;
const isPunctuation = (char) => /[\p{P}\p{S}]/u.test(char);
const isWhitespace = (char) => char === undefined || /\s/u.test(char);

// Tokens are one source character (`literal` when escaped and so never
// syntax) or a whole code span.
function inlineTokens(source) {
  const tokens = [];
  for (let index = 0; index < source.length;) {
    if (source[index] === '\\' && asciiPunctuation.test(source[index + 1] ?? '')) {
      tokens.push({ text: source[index + 1], literal: true });
      index += 2;
      continue;
    }
    if (source[index] === '`') {
      let open = index;
      while (source[open] === '`') open++;
      const length = open - index;
      let close = -1;
      for (let cursor = open; cursor < source.length;) {
        if (source[cursor] !== '`') { cursor++; continue; }
        let end = cursor;
        while (source[end] === '`') end++;
        if (end - cursor === length) { close = cursor; break; }
        cursor = end;
      }
      if (close < 0) {
        for (let count = 0; count < length; count++) tokens.push({ text: '`', literal: true });
        index = open;
        continue;
      }
      let code = source.slice(open, close);
      if (code.length >= 2 && code.startsWith(' ') && code.endsWith(' ') && /[^ ]/.test(code)) code = code.slice(1, -1);
      tokens.push({ code });
      index = close + length;
      continue;
    }
    const text = String.fromCodePoint(source.codePointAt(index));
    tokens.push({ text, literal: false });
    index += text.length;
  }
  return tokens;
}

// Flanking is decided by the source characters around a delimiter run; a code
// span borders its neighbours with a backtick.
function markDelimiterRuns(tokens) {
  const charOf = (token) => (token === undefined ? undefined : token.code !== undefined ? '`' : token.text);
  for (let start = 0; start < tokens.length;) {
    const char = tokens[start].literal ? null : tokens[start].text;
    if (!['*', '_', '~'].includes(char)) { start++; continue; }
    let end = start;
    while (tokens[end] && !tokens[end].literal && tokens[end].text === char) end++;
    const before = charOf(tokens[start - 1]);
    const after = charOf(tokens[end]);
    const left = !isWhitespace(after) && (!isPunctuation(after) || isWhitespace(before) || isPunctuation(before));
    const right = !isWhitespace(before) && (!isPunctuation(before) || isWhitespace(after) || isPunctuation(after));
    const run = {
      char,
      length: end - start,
      tokens: tokens.slice(start, end),
      canOpen: char === '_' ? left && (!right || isPunctuation(before)) : left,
      canClose: char === '_' ? right && (!left || isPunctuation(after)) : right,
    };
    for (const token of run.tokens) token.run = run;
    start = end;
  }
}

const syntax = (token, char) => token?.text === char && !token.literal;

// An inline link or image `[label](destination "title")` starting at `open`.
function linkAt(tokens, open) {
  let depth = 0;
  let close = -1;
  for (let index = open; index < tokens.length && close < 0; index++) {
    if (syntax(tokens[index], '[')) depth++;
    else if (syntax(tokens[index], ']') && --depth === 0) close = index;
  }
  if (close < 0 || !syntax(tokens[close + 1], '(')) return null;
  depth = 0;
  for (let index = close + 1; index < tokens.length; index++) {
    if (syntax(tokens[index], '(')) depth++;
    else if (syntax(tokens[index], ')') && --depth === 0) {
      const destination = tokens.slice(close + 2, index).map((token) => token.code ?? token.text).join('');
      if (!/^\s*(?:<[^<>\n]*>|[^\s<][^\s]*)?(?:\s+(?:"[^"]*"|'[^']*'|\([^()]*\)))?\s*$/.test(destination)) return null;
      return { label: tokens.slice(open + 1, close), end: index + 1 };
    }
  }
  return null;
}

// Match emphasis and strikethrough delimiters as CommonMark's
// process-emphasis procedure and GFM's strikethrough extension do, marking
// every consumed delimiter character `removed`.
function matchEmphasis(tokens) {
  const runs = [...new Set(tokens.map((token) => token.run).filter(Boolean))];
  for (const run of runs) run.remaining = [...run.tokens];
  for (let closerIndex = 0; closerIndex < runs.length; closerIndex++) {
    const closer = runs[closerIndex];
    while (closer.canClose && closer.remaining.length) {
      let openerIndex = closerIndex - 1;
      for (; openerIndex >= 0; openerIndex--) {
        const opener = runs[openerIndex];
        if (opener.char !== closer.char || !opener.canOpen || !opener.remaining.length) continue;
        if (closer.char === '~') {
          if (opener.length === closer.length && opener.length <= 2) break;
          continue;
        }
        const oddMatch = (opener.canClose || closer.canOpen) && (opener.length + closer.length) % 3 === 0
          && !(opener.length % 3 === 0 && closer.length % 3 === 0);
        if (!oddMatch) break;
      }
      if (openerIndex < 0) break;
      const opener = runs[openerIndex];
      const used = closer.char === '~' ? closer.length
        : opener.remaining.length >= 2 && closer.remaining.length >= 2 ? 2 : 1;
      for (const token of opener.remaining.splice(-used)) token.removed = true;
      for (const token of closer.remaining.splice(0, used)) token.removed = true;
      for (const between of runs.slice(openerIndex + 1, closerIndex)) between.remaining = [];
    }
  }
}

// The plain text GitHub renders for inline Markdown tokens.
function renderedText(tokens) {
  const reduced = [];
  for (let index = 0; index < tokens.length; index++) {
    const image = syntax(tokens[index], '!') && syntax(tokens[index + 1], '[');
    const link = syntax(tokens[index + (image ? 1 : 0)], '[') ? linkAt(tokens, index + (image ? 1 : 0)) : null;
    if (link) {
      reduced.push({ code: renderedText(link.label) });
      index = link.end - 1;
    } else {
      reduced.push(tokens[index]);
    }
  }
  matchEmphasis(reduced);
  return reduced.filter((token) => !token.removed).map((token) => token.code ?? token.text).join('');
}

// github-slugger: lowercase, keep letters, marks, numbers, `_`, `-` and spaces,
// then turn each space into `-`.
const slug = (text) => text.toLowerCase().replace(/[^\p{L}\p{M}\p{N}_\- ]/gu, '').replace(/ /g, '-');

function headingAnchor(heading) {
  const tokens = inlineTokens(heading);
  markDelimiterRuns(tokens);
  return slug(renderedText(tokens));
}

function headingIds(markdown) {
  const ids = new Set();
  const counts = new Map();
  for (const match of withoutFences(markdown).matchAll(/^ {0,3}#{1,6}[ \t]+(.+?)(?:[ \t]+#+)?[ \t]*$/gm)) {
    const base = headingAnchor(match[1]);
    const count = counts.get(base) ?? 0;
    counts.set(base, count + 1);
    ids.add(count ? `${base}-${count}` : base);
  }
  return ids;
}

// Requirements an archived delta promises must appear in the baseline, except
// the ones a REMOVED section retires.
function archivedRequirements(spec) {
  const requirements = [];
  let removed = false;
  for (const line of spec.split(/\r?\n/)) {
    const section = line.match(/^##\s+(ADDED|MODIFIED|REMOVED|RENAMED)\s+Requirements\s*$/i);
    if (section) { removed = section[1].toUpperCase() === 'REMOVED'; continue; }
    if (/^##\s+/.test(line)) { removed = false; continue; }
    const heading = line.match(/^### Requirement:\s*(.+)$/);
    if (heading && !removed) requirements.push(heading[1]);
  }
  return requirements;
}

// Requirements a delta retires in its REMOVED section.
function retiredRequirements(spec) {
  const requirements = [];
  let removed = false;
  for (const line of spec.split(/\r?\n/)) {
    const section = line.match(/^##\s+(ADDED|MODIFIED|REMOVED|RENAMED)\s+Requirements\s*$/i);
    if (section) { removed = section[1].toUpperCase() === 'REMOVED'; continue; }
    if (/^##\s+/.test(line)) { removed = false; continue; }
    const heading = line.match(/^### Requirement:\s*(.+)$/);
    if (heading && removed) requirements.push(heading[1]);
  }
  return requirements;
}

const files = await walk(root);
const markdownFiles = files.filter((file) => file.endsWith('.md'));
const texts = new Map(await Promise.all(markdownFiles.map(async (file) => [file, await readFile(file, 'utf8')])));
let links = 0;

for (const [file, markdown] of texts) {
  const prose = withoutFences(markdown);
  const inline = [...prose.matchAll(/!?\[[^\]\n]*\]\(\s*(<[^>]+>|[^\s)]+)(?:\s+["'][^\n]*?["'])?\s*\)/g)].map((match) => match[1]);
  const definitions = [...prose.matchAll(/^\s*\[[^\]]+\]:\s*(<[^>]+>|\S+)/gm)].map((match) => match[1]);
  for (let target of [...inline, ...definitions]) {
    target = target.replace(/^<|>$/g, '');
    if (/^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(target)) continue;
    const hashIndex = target.indexOf('#');
    const encodedPath = hashIndex < 0 ? target : target.slice(0, hashIndex);
    const encodedAnchor = hashIndex < 0 ? '' : target.slice(hashIndex + 1);
    let localPath;
    let anchor;
    try {
      localPath = decodeURIComponent(encodedPath.split('?')[0]);
      anchor = decodeURIComponent(encodedAnchor);
    } catch {
      fail(`${relative(file)}: invalid encoded link ${target}`);
      continue;
    }
    const destination = localPath
      ? path.resolve(localPath.startsWith('/') ? root : path.dirname(file), localPath.replace(/^\//, ''))
      : file;
    const rel = path.relative(root, destination);
    if (rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel)) {
      fail(`${relative(file)}: link escapes repository: ${target}`);
      continue;
    }
    links++;
    if (!await exists(destination)) {
      fail(`${relative(file)}: missing local link ${target}`);
    } else if (anchor && texts.has(destination) && !headingIds(texts.get(destination)).has(anchor)) {
      fail(`${relative(file)}: missing Markdown anchor ${target}`);
    }
  }
}

const plan = JSON.parse(await read('docs/plan.json'));
const optionalPlanning = await loadOptionalPlanning(root, plan, expectedCapabilities);
for (const error of optionalPlanning.errors) fail(error);

// Fixture registrations locate cases; only the acceptance manifest binds them
// to product capabilities. Fixture labels and suite names do not imply a binding.
const fixturePathsBySuite = new Map();
const nonempty = (value) => typeof value === 'string' && value.trim().length > 0;
const evalManifestPath = 'fixtures/evaluation/manifest.json';
const evalManifestStat = await exists(path.join(root, evalManifestPath));
if (!evalManifestStat?.isFile()) {
  fail(`${evalManifestPath}: required evaluation fixture manifest is missing`);
} else {
  let evalManifest;
  try { evalManifest = JSON.parse(await read(evalManifestPath)); }
  catch (error) { fail(`${evalManifestPath}: ${error.message}`); }
  if (evalManifest !== undefined) {
    if (evalManifest?.format !== 'mneme.evaluation-fixtures' || evalManifest.version !== 1 || !Array.isArray(evalManifest.fixtures)) {
      fail(`${evalManifestPath}: invalid evaluation fixture manifest envelope`);
    } else {
      for (const entry of evalManifest.fixtures) {
        if (!entry || typeof entry.suite !== 'string' || !entry.suite.trim()
          || typeof entry.path !== 'string' || !entry.path.trim()) {
          fail(`${evalManifestPath}: fixture entry must declare non-empty suite and path`);
          continue;
        }
        const fixtureFile = path.join(root, 'fixtures/evaluation', entry.path);
        const relFixture = path.relative(path.join(root, 'fixtures/evaluation'), fixtureFile);
        if (relFixture === '..' || relFixture.startsWith(`..${path.sep}`) || path.isAbsolute(relFixture)) {
          fail(`${evalManifestPath}: fixture path escapes fixtures/evaluation: ${entry.path}`);
          continue;
        }
        if (!(await exists(fixtureFile))?.isFile()) {
          fail(`${evalManifestPath}: missing fixture file fixtures/evaluation/${entry.path} for suite ${entry.suite}`);
          continue;
        }
        if (entry.capabilities !== undefined
          && (!Array.isArray(entry.capabilities) || !entry.capabilities.every(nonempty))) {
          fail(`${evalManifestPath}: fixture entry ${entry.id ?? entry.suite} has invalid capabilities list`);
        }
        const paths = fixturePathsBySuite.get(entry.suite) ?? [];
        paths.push(relative(fixtureFile));
        fixturePathsBySuite.set(entry.suite, paths);
      }
    }
  }
}

// Check that declared IDs resolve to actual fixtures. The evaluator owns runner
// recognition, exact case coverage, and whether the cases pass.
const fixtureCasesBySuite = new Map();
async function fixtureCaseIds(suite) {
  if (fixtureCasesBySuite.has(suite)) return fixtureCasesBySuite.get(suite);
  const ids = new Set();
  for (const file of fixturePathsBySuite.get(suite)) {
    try {
      const fixture = JSON.parse(await read(file));
      if (fixture?.format !== 'mneme.fixture-file' || fixture.version !== 1
        || fixture.suite !== suite || !Array.isArray(fixture.cases)) {
        fail(`${file}: invalid fixture envelope for suite ${suite}`);
        continue;
      }
      for (const entry of fixture.cases) ids.add(entry?.id);
    } catch (error) {
      fail(`${file}: ${error.message}`);
    }
  }
  fixtureCasesBySuite.set(suite, ids);
  return ids;
}

const requiredCapsPath = 'acceptance/required-capabilities.json';
const acceptanceByCapability = new Map();
if ((await exists(path.join(root, requiredCapsPath)))?.isFile()) {
  let requiredCaps;
  try { requiredCaps = JSON.parse(await read(requiredCapsPath)); }
  catch (error) { fail(`${requiredCapsPath}: ${error.message}`); }
  if (requiredCaps !== undefined) {
    if (requiredCaps?.format !== 'mneme.required-capabilities' || requiredCaps.version !== 1 || !Array.isArray(requiredCaps.capabilities)) {
      fail(`${requiredCapsPath}: invalid required-capabilities envelope`);
    } else {
      for (const entry of requiredCaps.capabilities) {
        if (!nonempty(entry?.capability) || !nonempty(entry.change)) {
          fail(`${requiredCapsPath}: each binding must name a capability and change`);
          continue;
        }
        const { capability, change, suites, cases } = entry;
        const label = `${requiredCapsPath}: capability ${capability}`;
        if (acceptanceByCapability.has(capability)) fail(`${label} has duplicate bindings`);
        acceptanceByCapability.set(capability, change);
        if (!Array.isArray(suites) || !suites.length || !suites.every(nonempty)
          || new Set(suites).size !== suites.length) {
          fail(`${label} must name at least one required suite without duplicates`);
          continue;
        }
        if (!cases || typeof cases !== 'object' || Array.isArray(cases)
          || Object.keys(cases).some((suite) => !suites.includes(suite))) {
          fail(`${label} must declare cases keyed by its required suites only`);
          continue;
        }
        for (const suite of suites) {
          if (!fixturePathsBySuite.has(suite)) {
            fail(`${label} references unregistered suite ${suite}`);
            continue;
          }
          const ids = cases[suite];
          if (!Object.hasOwn(cases, suite) || !Array.isArray(ids) || !ids.length
            || !ids.every(nonempty) || new Set(ids).size !== ids.length) {
            fail(`${label} suite ${suite} must declare at least one case ID without duplicates`);
            continue;
          }
          const fixtureIds = await fixtureCaseIds(suite);
          for (const id of ids) {
            if (!fixtureIds.has(id)) fail(`${label} suite ${suite} references missing fixture case ${id}`);
          }
        }
      }
    }
  }
}

if (plan.formatVersion !== 1) fail('docs/plan.json: unsupported formatVersion');
if (!['proposal-only', 'active', 'complete'].includes(plan.state)) fail('docs/plan.json: unsupported state');
const changes = new Map();
const capabilities = new Set();
const productCapabilities = new Set();
for (const change of plan.changes) {
  if (changes.has(change.id)) fail(`Duplicate change ID: ${change.id}`);
  if (capabilities.has(change.capability)) fail(`Duplicate capability owner: ${change.capability}`);
  if (!/^[a-z][a-z0-9-]*$/.test(change.id) || !/^[a-z][a-z0-9-]*$/.test(change.capability)) {
    fail(`Invalid change or capability name: ${change.id}`);
  }
  if (!Array.isArray(change.dependencies)) fail(`${change.id}: dependencies must be an array`);
  if (change.kind !== undefined && change.kind !== 'tooling') {
    fail(`${change.id}: unsupported kind ${JSON.stringify(change.kind)}`);
  }
  if (change.graduatedFrom !== undefined && change.graduatedFrom !== 'experiments') {
    fail(`${change.id}: unsupported graduatedFrom ${JSON.stringify(change.graduatedFrom)}`);
  }
  const status = change.status === undefined ? 'planned' : change.status;
  if (!['planned', 'in_progress', 'implemented'].includes(status)) fail(`${change.id}: unsupported status ${status}`);
  if (plan.state === 'proposal-only' && status !== 'planned') {
    fail(`${change.id}: proposal-only plan requires planned status`);
  }
  if (plan.state === 'complete' && status !== 'implemented') {
    fail(`${change.id}: complete plan requires implemented status`);
  }
  if (change.kind !== 'tooling' && (status === 'implemented' || change.graduatedFrom === 'experiments')) {
    if (acceptanceByCapability.get(change.capability) !== change.id) {
      fail(`${change.id}: capability ${change.capability} requires an explicit suite/case binding for its owning change in ${requiredCapsPath}`);
    }
  }
  changes.set(change.id, change);
  capabilities.add(change.capability);
  // A `"kind": "tooling"` entry is assurance or lint tooling, not a product
  // capability, so it never counts as planned product scope.
  if (change.kind !== 'tooling') productCapabilities.add(change.capability);
}

// Status prose must agree with docs/plan.json: a complete plan cannot be
// described as work that remains open, a plan with pending changes cannot be
// described as fully implemented, and a stated count of planned capabilities
// must be the plan's product capability count.
const statusFiles = ['README.md', 'AGENTS.md', 'openspec/config.yaml', 'openspec/specs/README.md'];
const numberWords = new Map([
  ['zero', 0], ['one', 1], ['two', 2], ['three', 3], ['four', 4], ['five', 5], ['six', 6],
  ['seven', 7], ['eight', 8], ['nine', 9], ['ten', 10], ['eleven', 11], ['twelve', 12],
  ['thirteen', 13], ['fourteen', 14], ['fifteen', 15], ['sixteen', 16], ['seventeen', 17],
  ['eighteen', 18], ['nineteen', 19], ['twenty', 20],
]);
const openClaims = [
  /\b(?:remain|remains|remaining)\s+(?:active|open|unimplemented|incomplete|intended|planned)\b/i,
  /\bstill\s+(?:active|open|unimplemented|incomplete|intended|planned)\b/i,
  /\bcapabilit(?:y|ies)\s+(?:are|is|remain|remains)\s+active\b/i,
  /\bnot\s+yet\s+implemented\b/i,
  /\b(?:is|are)\s+not\s+implemented\b/i,
  /\b(?:required\s+)?suites\s+(?:are|remain)\s+(?:absent|missing)\b/i,
];
// A stated total of planned capabilities must be the plan's product count, and
// only a complete plan may call that scope complete.
const allCompleteClaim = /\ball\s+([a-z]+|\d+)\s+(?:planned\s+|product\s+)?capabilities\s+(?:are|is)\s+(?:complete|implemented)\b/i;
const excerpt = (text, match) => text
  .slice(Math.max(0, match.index - 40), match.index + match[0].length + 40)
  .replace(/\s+/g, ' ').trim();
for (const file of statusFiles) {
  if (!await exists(path.join(root, file))) continue;
  const text = await read(file);
  const prose = file.endsWith('.md') ? withoutFences(text) : text;
  if (plan.state === 'complete') {
    const reported = [];
    for (const claim of openClaims) {
      for (const match of prose.matchAll(new RegExp(claim.source, `${claim.flags}g`))) {
        // Overlapping patterns describe one sentence; report it once.
        if (reported.some((index) => Math.abs(index - match.index) <= 40)) continue;
        reported.push(match.index);
        fail(`${file}: status prose contradicts docs/plan.json (state complete): "${excerpt(prose, match)}"`);
      }
    }
  }
  const claim = prose.match(allCompleteClaim);
  if (claim) {
    const stated = numberWords.get(claim[1].toLowerCase()) ?? (/^\d+$/.test(claim[1]) ? Number(claim[1]) : null);
    if (plan.state !== 'complete') {
      fail(`${file}: status prose claims every capability is implemented while docs/plan.json is ${plan.state}`);
    } else if (stated !== null && stated !== productCapabilities.size) {
      const productCount = productCapabilities.size === 1 ? '1 product capability' : `${productCapabilities.size} product capabilities`;
      fail(`${file}: status prose claims ${claim[1]} planned capabilities but docs/plan.json has ${productCount}`);
    }
  }
}

// Prose totals restate docs/plan.json, docs/experiments.json and the engine
// pin. A stated total must be the current one, and only a complete plan may be
// called complete; prose that links the source instead never goes stale.
const toolingChanges = plan.changes.filter((change) => change.kind === 'tooling').length;
// An untrusted optional inventory already failed above; its total is unknown.
const experimentChanges = optionalPlanning.trusted ? optionalPlanning.optional.size : null;
const tensWords = ['twenty', 'thirty', 'forty', 'fifty', 'sixty', 'seventy', 'eighty', 'ninety'];
function statedNumber(word) {
  const lower = word.toLowerCase();
  if (/^\d+$/.test(lower)) return Number(lower);
  if (numberWords.has(lower)) return numberWords.get(lower);
  const [tens, unit] = lower.split('-');
  const tensIndex = tensWords.indexOf(tens);
  if (tensIndex < 0) return null;
  const unitValue = unit === undefined ? 0 : numberWords.get(unit);
  return unitValue !== undefined && unitValue < 10 ? 20 + 10 * tensIndex + unitValue : null;
}
const numeral = String.raw`(\d+|[a-z]+(?:-[a-z]+)?)`;
const totalClaims = [
  [String.raw`${numeral} changes \(\s*${numeral} product capabilit`, plan.changes.length, 'changes in docs/plan.json'],
  [String.raw`${numeral} product capabilit(?:y|ies)\b`, productCapabilities.size, 'product capabilities in docs/plan.json'],
  [String.raw`${numeral} tooling capabilit(?:y|ies)\b`, toolingChanges, 'tooling capabilities in docs/plan.json'],
  [String.raw`${numeral} optional experiments?\b`, experimentChanges, 'changes in docs/experiments.json'],
  [String.raw`${numeral} (?:headless )?(?:backend|engine) (?:libraries|crates)\b`, CORE_CRATES.length, 'pinned engine crates'],
].map(([source, expected, owner]) => ({ pattern: new RegExp(String.raw`\b${source}`, 'gi'), expected, owner }));
const planCompleteClaim = /\b(?:current|admitted)\s+plan\s+(?:is\s+)?complete\b|\bcomplete\s+for\s+the\s+admitted\s+plan\b/gi;
const totalFiles = [
  'README.md', 'AGENTS.md', 'development.md', 'prompts/implement-mneme.md', 'skills/mneme/SKILL.md',
  'docs/architecture.md', 'docs/reuse.md', 'docs/roadmap.md', 'docs/implementation-loop.md',
  'docs/implementation-coverage.md', 'openspec/specs/README.md',
];
for (const file of totalFiles) {
  if (!await exists(path.join(root, file))) continue;
  const prose = withoutFences(await read(file));
  const lineOf = (index) => prose.slice(0, index).split('\n').length;
  for (const { pattern, expected, owner } of totalClaims) {
    if (expected === null) continue;
    for (const match of prose.matchAll(pattern)) {
      const stated = statedNumber(match[1]);
      if (stated !== null && stated !== expected) {
        fail(`${file}:${lineOf(match.index)}: states "${match[0]}" but there are ${expected} ${owner}; link the source instead of restating its total`);
      }
    }
  }
  if (plan.state !== 'complete') {
    for (const match of prose.matchAll(planCompleteClaim)) {
      fail(`${file}:${lineOf(match.index)}: "${match[0]}" contradicts docs/plan.json (state ${plan.state})`);
    }
  }
}

const visiting = new Set();
const visited = new Set();
function visit(id, chain = []) {
  if (!changes.has(id)) { fail(`Unknown dependency: ${[...chain, id].join(' -> ')}`); return; }
  if (visiting.has(id)) { fail(`Dependency cycle: ${[...chain, id].join(' -> ')}`); return; }
  if (visited.has(id)) return;
  visiting.add(id);
  for (const dependency of changes.get(id).dependencies ?? []) visit(dependency, [...chain, id]);
  visiting.delete(id);
  visited.add(id);
}
for (const id of changes.keys()) visit(id);

const changeRoot = path.join(root, 'openspec/changes');
const archiveEntries = await directoryEntries(root, 'openspec/changes/archive');
const optionalPaths = new Set();
const optionalBaselines = new Set();
if (optionalPlanning.trusted) {
  for (const change of optionalPlanning.optional.values()) {
    const audit = await auditOptionalChange(root, change, archiveEntries);
    for (const error of audit.errors) fail(error);
    if (!audit.errors.length && audit.base) {
      optionalPaths.add(audit.base);
      if (change.status === 'implemented') {
        optionalBaselines.add(`openspec/specs/${change.capability}/spec.md`);
      }
    }
  }
}
for (const entry of await readdir(changeRoot, { withFileTypes: true })) {
  if (entry.name !== 'archive' && !changes.has(entry.name)
    && !optionalPaths.has(`openspec/changes/${entry.name}`)) {
    fail(`Unlisted active change: ${entry.name}`);
  }
}

// A later archived change may retire a requirement an earlier one added. The
// baseline then no longer carries it, so the earlier archive's promise is
// exempt for exactly the requirements an archived REMOVED section names.
const retiredByCapability = new Map();
for (const file of files) {
  const match = relative(file).match(/^openspec\/changes\/archive\/[^/]+\/specs\/([a-z][a-z0-9-]*)\/spec\.md$/);
  if (!match) continue;
  const retired = retiredByCapability.get(match[1]) ?? new Set();
  for (const requirement of retiredRequirements(await read(relative(file)))) retired.add(requirement);
  retiredByCapability.set(match[1], retired);
}

let requirements = 0;
let scenarios = 0;
let tasks = 0;
let completedTasks = 0;
for (const change of changes.values()) {
  const status = change.status === undefined ? 'planned' : change.status;
  const activePath = `openspec/changes/${change.id}`;
  const matchingArchives = archiveEntries.filter((entry) => entry.isDirectory()
    && /^\d{4}-\d{2}-\d{2}-/.test(entry.name) && entry.name.slice(11) === change.id);
  let base = activePath;
  if (status === 'implemented') {
    const archivePrefix = 'openspec/changes/archive/';
    if (typeof change.archivePath !== 'string'
      || !change.archivePath.startsWith(archivePrefix)
      || !/^\d{4}-\d{2}-\d{2}-[a-z][a-z0-9-]*$/.test(change.archivePath.slice(archivePrefix.length))
      || change.archivePath.slice(archivePrefix.length + 11) !== change.id) {
      fail(`${change.id}: implemented change requires archivePath openspec/changes/archive/YYYY-MM-DD-${change.id}`);
      continue;
    }
    base = change.archivePath;
    if (await exists(path.join(root, activePath))) fail(`${change.id}: implemented change still has an active directory`);
    if (matchingArchives.length > 1) fail(`${change.id}: multiple archive directories claim this change`);
  } else if (Object.hasOwn(change, 'archivePath')) {
    fail(`${change.id}: only implemented changes may have archivePath`);
  }
  if (status !== 'implemented' && matchingArchives.length) {
    fail(`${change.id}: active change already has an archive directory`);
  }
  const expected = ['.openspec.yaml', 'proposal.md', 'design.md', 'tasks.md', `specs/${change.capability}/spec.md`];
  let complete = true;
  for (const artifact of expected) {
    if (!(await exists(path.join(root, base, artifact)))?.isFile()) {
      fail(`${base}: missing ${artifact}`);
      complete = false;
    }
  }
  if (!complete) continue;
  const [metadata, proposal, taskText] = await Promise.all([
    read(`${base}/.openspec.yaml`), read(`${base}/proposal.md`),
    read(`${base}/tasks.md`),
  ]);
  if (!/^schema:\s*spec-driven\s*$/m.test(metadata)) fail(`${base}: expected spec-driven schema`);
  if (!/^created:\s*\d{4}-\d{2}-\d{2}\s*$/m.test(metadata)) fail(`${base}: missing creation date`);
  if (!proposal.includes(`\`${change.capability}\``)) fail(`${base}: proposal does not declare its capability`);
  for (const dependency of change.dependencies) {
    if (!proposal.includes(dependency)) fail(`${base}: proposal omits prerequisite ${dependency}`);
  }
  // A change may carry deltas for several capabilities, each in its own
  // `specs/<capability>/spec.md`; the declared capability stays mandatory.
  const deltaCapabilities = files
    .filter((file) => relative(file).startsWith(`${base}/specs/`) && file.endsWith('/spec.md'))
    .map((file) => relative(file).slice(`${base}/specs/`.length, -'/spec.md'.length));
  for (const name of deltaCapabilities) {
    if (!/^[a-z][a-z0-9-]*$/.test(name)) fail(`${base}: unexpected capability spec path specs/${name}/spec.md`);
  }
  const deltaSpecs = new Map(await Promise.all(deltaCapabilities.map(async (name) => [
    name, await read(`${base}/specs/${name}/spec.md`),
  ])));
  const taskMatches = [...taskText.matchAll(/^- \[([ xX])\]\s+(\d+\.\d+)\s+(.+)$/gm)];
  if (taskMatches.length === 0) fail(`${base}: no numbered implementation tasks`);
  const taskIds = new Set();
  let changeCompletedTasks = 0;
  for (const match of taskMatches) {
    if (taskIds.has(match[2])) fail(`${base}: duplicate task ${match[2]}`);
    taskIds.add(match[2]);
    tasks++;
    if (match[1] !== ' ') {
      completedTasks++;
      changeCompletedTasks++;
    } else if (status === 'implemented') {
      fail(`${base}: implemented change has unfinished task ${match[2]}`);
    }
  }
  if (status === 'in_progress' && taskMatches.length > 0
    && changeCompletedTasks === taskMatches.length
    && !/^\s*[-*+] \[ \]\s+/m.test(taskText)) {
    fail(`${base}: in_progress change has 100% tasks checked [x] without archival; archive the change and populate its baseline`);
  }
  if (status === 'implemented') {
    for (const [capability, deltaSpec] of deltaSpecs) {
      const baselinePath = `openspec/specs/${capability}/spec.md`;
      if (!(await exists(path.join(root, baselinePath)))?.isFile()) {
        fail(`${change.id}: implemented change has no baseline ${baselinePath}`);
        continue;
      }
      const baseline = await read(baselinePath);
      if (!/^### Requirement:/m.test(baseline) || !/^#### Scenario:/m.test(baseline)) {
        fail(`${baselinePath}: implemented baseline must contain requirements and scenarios`);
      }
      const baselineRequirements = new Set([...baseline.matchAll(/^### Requirement:\s*(.+)$/gm)].map((match) => match[1]));
      const retired = retiredByCapability.get(capability) ?? new Set();
      for (const requirement of archivedRequirements(deltaSpec)) {
        if (!baselineRequirements.has(requirement) && !retired.has(requirement)) {
          fail(`${baselinePath}: missing archived requirement ${requirement}`);
        }
      }
    }
  }
  for (const deltaSpec of deltaSpecs.values()) {
    requirements += [...deltaSpec.matchAll(/^### Requirement:/gm)].length;
    scenarios += [...deltaSpec.matchAll(/^#### Scenario:/gm)].length;
  }
}

if (plan.state === 'proposal-only') {
  if (completedTasks) fail(`Proposal-only plan contains ${completedTasks} completed implementation tasks`);
  const baselines = files.filter((file) => /^openspec\/specs\/.+\/spec\.md$/.test(relative(file))
    && !optionalBaselines.has(relative(file)));
  if (baselines.length) fail('Proposal-only plan unexpectedly contains implemented baseline specs');
}

if (errors.length) {
  for (const error of errors) console.error(`ERROR: ${error}`);
  process.exitCode = 1;
} else {
  console.log(`Documentation checks passed: ${markdownFiles.length} Markdown files, ${links} local links.`);
  console.log(`Plan: ${changes.size} changes, ${capabilities.size} capabilities, acyclic dependencies.`);
  console.log(`Optional experiments: ${optionalPlanning.optional.size}.`);
  console.log(`Specifications: ${requirements} requirements, ${scenarios} scenarios, ${tasks} tasks (${completedTasks} completed).`);
}
