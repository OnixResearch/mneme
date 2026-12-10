#!/usr/bin/env node
// Repository rules enforced as code rather than stated to agents. Every failure
// names the rule it enforces, so the rule needs no other prose.
//
//   node scripts/check-repo-policy.mjs [--root DIR] [--lower-ceilings] [--lower-loc-ceilings]
//
// 1. Bug-class lint suppressions never grow: each (file, lint) count is capped
//    by scripts/suppression-ceilings.json, a lint without a ceiling is banned,
//    and a ceiling above the remaining count must be lowered (one-way ratchet).
// 2. Production Rust files stay <= 1,500 LoC: any new production `.rs` file
//    above 1,500 lines fails closed, and grandfathered legacy monoliths listed
//    in scripts/loc-ceilings.json may never grow past their ceiling.
// 3. The product is Rust: JavaScript and TypeScript are planning tooling under
//    scripts/ and experiments/, or thin zero-dependency client SDK bindings
//    under sdks/typescript/, and package.json declares no runtime package.
// 4. Tracked text holds no credentials.
import { readdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const CEILINGS_PATH = 'scripts/suppression-ceilings.json';
const CEILINGS_FORMAT = 'mneme.suppression-ceilings';
export const LOC_CEILINGS_PATH = 'scripts/loc-ceilings.json';
const LOC_CEILINGS_FORMAT = 'mneme.loc-ceilings';
export const MAX_PRODUCTION_RS_LOC = 1500;

// A suppression of one of these hides the defect class the lint exists to
// catch. Octet lints are written bare (`#[allow(unknown_lints, ignored_result)]`).
export const BUG_CLASS_LINTS = new Set([
  'catch_all_on_enum', 'foreign_enum_catch_all', 'state_machine_exhaustiveness',
  'sentinel_fallback', 'ignored_result', 'unbounded_collection_growth', 'explicit_defaults',
  'unchecked_narrowing', 'raw_arithmetic_overflow', 'no_unwrap', 'no_expect', 'no_panic',
  'unused_must_use', 'clippy::unwrap_used', 'clippy::expect_used', 'clippy::panic',
]);
// Test code fails loudly at the assertion point, so it may unwrap, expect and panic.
export const TEST_EXEMPT_LINTS = new Set([
  'no_unwrap', 'no_expect', 'no_panic', 'clippy::unwrap_used', 'clippy::expect_used', 'clippy::panic',
]);

const SKIP_DIRECTORIES = new Set([
  '.git', '.direnv', '.lake', '.local', '.mneme-loop', '.runtime', 'coverage', 'node_modules', 'target', 'vendor',
]);
const SCRIPT_EXTENSIONS = new Set(['.js', '.mjs', '.cjs', '.ts', '.mts', '.cts', '.tsx', '.jsx', '.vue', '.svelte']);
const TOOLING_ROOTS = ['scripts/', 'experiments/'];
const THIN_SDK_ROOTS = ['sdks/typescript/'];
const ALLOWED_SCRIPT_ROOTS = [...TOOLING_ROOTS, ...THIN_SDK_ROOTS];
const RUNTIME_PACKAGE_FIELDS = ['dependencies', 'optionalDependencies', 'peerDependencies', 'bundleDependencies', 'bundledDependencies', 'bin', 'main', 'exports'];
const CREDENTIAL_PATTERNS = [
  ['private key block', /-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----/],
  ['GitHub token', /\b(?:gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{22,})\b/],
  ['Slack token', /\bxox[abprs]-[A-Za-z0-9-]{10,}/],
  ['AWS access key id', /\b(?:AKIA|ASIA)[0-9A-Z]{16}\b/],
  ['Google API key', /\bAIza[0-9A-Za-z_-]{35}\b/],
  ['secret API key', /\bsk-(?:proj-|ant-)?[A-Za-z0-9_-]{32,}/],
];

/** Repository-relative POSIX paths of every file outside generated or external trees. */
export async function repositoryFiles(root, directory = '') {
  const files = [];
  for (const entry of await readdir(path.join(root, directory), { withFileTypes: true })) {
    if (SKIP_DIRECTORIES.has(entry.name) || entry.name === 'result' || entry.name.startsWith('result-')) continue;
    const relative = directory ? `${directory}/${entry.name}` : entry.name;
    if (entry.isDirectory()) files.push(...await repositoryFiles(root, relative));
    else if (entry.isFile()) files.push(relative);
  }
  return files.sort();
}

/** `source` with comments and string, char and byte literals blanked; newlines kept. */
export function maskRust(source) {
  const out = source.split('');
  const blank = (from, to) => {
    for (let index = from; index < to && index < out.length; index++) if (out[index] !== '\n') out[index] = ' ';
  };
  const sticky = (pattern, index) => {
    pattern.lastIndex = index;
    return pattern.exec(source);
  };
  const rawString = /[bc]?r(#*)"/y;
  const plainString = /[bc]?"/y;
  const charLiteral = /b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]{1,6}\}|[^\n])|[^\\'\n])'/uy;
  let index = 0;
  while (index < source.length) {
    if (source.startsWith('//', index)) {
      const end = source.indexOf('\n', index);
      const stop = end < 0 ? source.length : end;
      blank(index, stop);
      index = stop;
      continue;
    }
    if (source.startsWith('/*', index)) {
      let depth = 0;
      let cursor = index;
      do {
        if (source.startsWith('/*', cursor)) { depth++; cursor += 2; }
        else if (source.startsWith('*/', cursor)) { depth--; cursor += 2; }
        else cursor++;
      } while (depth > 0 && cursor < source.length);
      blank(index, cursor);
      index = cursor;
      continue;
    }
    // A literal prefix cannot continue an identifier (`expr"` is not Rust).
    if (index === 0 || !/[\p{L}\p{N}_]/u.test(source[index - 1])) {
      const raw = sticky(rawString, index);
      if (raw) {
        const end = source.indexOf(`"${raw[1]}`, index + raw[0].length);
        const stop = end < 0 ? source.length : end + 1 + raw[1].length;
        blank(index, stop);
        index = stop;
        continue;
      }
      const plain = sticky(plainString, index);
      if (plain) {
        let cursor = index + plain[0].length;
        while (cursor < source.length && source[cursor] !== '"') cursor += source[cursor] === '\\' ? 2 : 1;
        blank(index, cursor + 1);
        index = cursor + 1;
        continue;
      }
      const character = sticky(charLiteral, index);
      if (character) {
        blank(index, index + character[0].length);
        index += character[0].length;
        continue;
      }
    }
    index++;
  }
  return out.join('');
}

function closingBracket(code, open, opener, closer) {
  let depth = 0;
  for (let index = open; index < code.length; index++) {
    if (code[index] === opener) depth++;
    else if (code[index] === closer && --depth === 0) return index;
  }
  return -1;
}

// The comma-separated items of `text` at parenthesis depth zero.
function topLevelItems(text) {
  const items = [];
  let depth = 0;
  let start = 0;
  for (let index = 0; index < text.length; index++) {
    if (text[index] === '(') depth++;
    else if (text[index] === ')') depth--;
    else if (text[index] === ',' && depth === 0) {
      items.push(text.slice(start, index).trim());
      start = index + 1;
    }
  }
  items.push(text.slice(start).trim());
  return items.filter(Boolean);
}

const LINT_PATH = /^[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)*$/;
const mentionsTest = (predicate) => /\btest\b/.test(predicate) && !/\bnot\s*\(\s*test\s*\)/.test(predicate);

// Lints named by every `allow(...)`/`expect(...)` inside one attribute body.
function suppressedLints(body) {
  const lints = [];
  for (const match of body.matchAll(/(?<![\w:])(?:allow|expect)\s*\(/g)) {
    const open = match.index + match[0].length - 1;
    const close = closingBracket(body, open, '(', ')');
    if (close < 0) continue;
    for (const item of topLevelItems(body.slice(open + 1, close))) {
      if (LINT_PATH.test(item)) lints.push(item.replace(/^(?:octet|tigerstyle|dylint)::/, ''));
    }
  }
  return lints;
}

function cfgAttrPredicate(body) {
  const match = /^\s*cfg_attr\s*\(/.exec(body);
  if (!match) return null;
  const open = match[0].length - 1;
  const close = closingBracket(body, open, '(', ')');
  return close < 0 ? null : topLevelItems(body.slice(open + 1, close))[0] ?? null;
}

function isTestCfg(body) {
  const match = /^\s*cfg\s*\(/.exec(body);
  return match !== null && mentionsTest(body.slice(match[0].length));
}

/** Every lint suppression in one Rust file, with whether it applies only to test code. */
export function suppressionsIn(source, relativePath) {
  const testFile = /(?:^|\/)tests(?:\/|\.rs$)/.test(relativePath) || /_tests\.rs$/.test(relativePath);
  const code = maskRust(source);
  const lineOf = (index) => source.slice(0, index).split('\n').length;
  const found = [];
  const scopes = [testFile];
  let pending = [];
  let pendingTest = false;
  const settle = (isTest) => {
    for (const record of pending) record.test ||= isTest;
    pending = [];
    pendingTest = false;
  };
  const attribute = /#(!?)\s*\[/y;
  for (let index = 0; index < code.length; index++) {
    const character = code[index];
    if (character === '#') {
      attribute.lastIndex = index;
      const hit = attribute.exec(code);
      if (hit) {
        const open = index + hit[0].length - 1;
        const close = closingBracket(code, open, '[', ']');
        if (close < 0) break;
        const body = code.slice(open + 1, close);
        const inner = hit[1] === '!';
        const predicate = cfgAttrPredicate(body);
        const conditional = predicate !== null && mentionsTest(predicate);
        if (isTestCfg(body)) {
          if (inner) scopes[scopes.length - 1] = true;
          else pendingTest = true;
        }
        const records = suppressedLints(body).map((lint) => ({
          lint, line: lineOf(index), test: conditional || (inner && scopes.at(-1)),
        }));
        found.push(...records);
        if (!inner) pending.push(...records);
        index = close;
        continue;
      }
    }
    if (character === '{') {
      const isTest = scopes.at(-1) || pendingTest;
      settle(isTest);
      scopes.push(isTest);
    } else if (character === '}') {
      settle(scopes.at(-1));
      if (scopes.length > 1) scopes.pop();
    } else if (character === ';') {
      settle(scopes.at(-1) || pendingTest);
    }
  }
  settle(scopes.at(-1));
  return found;
}

/** Counted bug-class suppressions: path -> lint -> count. */
export async function countSuppressions(root, files) {
  const counts = new Map();
  for (const file of files) {
    if (!file.startsWith('crates/') || !file.endsWith('.rs')) continue;
    for (const { lint, test } of suppressionsIn(await readFile(path.join(root, file), 'utf8'), file)) {
      if (!BUG_CLASS_LINTS.has(lint) || (test && TEST_EXEMPT_LINTS.has(lint))) continue;
      const perFile = counts.get(file) ?? new Map();
      perFile.set(lint, (perFile.get(lint) ?? 0) + 1);
      counts.set(file, perFile);
    }
  }
  return counts;
}

async function readCeilings(root) {
  let document;
  try {
    document = JSON.parse(await readFile(path.join(root, CEILINGS_PATH), 'utf8'));
  } catch (error) {
    if (error.code === 'ENOENT') return {};
    throw new Error(`${CEILINGS_PATH}: ${error.message}`);
  }
  if (document.format !== CEILINGS_FORMAT || document.version !== 1 || typeof document.ceilings !== 'object') {
    throw new Error(`${CEILINGS_PATH} must be {"format": "${CEILINGS_FORMAT}", "version": 1, "ceilings": {...}}`);
  }
  return document.ceilings;
}

export function ceilingDocument(ceilings) {
  const sorted = Object.fromEntries(Object.keys(ceilings).sort().map((file) => [
    file, Object.fromEntries(Object.keys(ceilings[file]).sort().map((lint) => [lint, ceilings[file][lint]])),
  ]));
  return `${JSON.stringify({ format: CEILINGS_FORMAT, version: 1, ceilings: sorted }, null, 2)}\n`;
}

/** Errors for suppressions above their ceilings and ceilings above their suppressions. */
export function ceilingErrors(counts, ceilings) {
  const errors = [];
  for (const [file, perFile] of counts) {
    for (const [lint, count] of perFile) {
      const ceiling = ceilings[file]?.[lint] ?? 0;
      if (count > ceiling) {
        errors.push(`${file}: ${count} suppression(s) of ${lint}, ceiling ${ceiling}. `
          + 'Bug-class lints are not suppressed: encode the invariant in types (exhaustive match, '
          + '#[must_use], newtypes, bounded capacities) or fix the root cause.');
      }
    }
  }
  for (const [file, perFile] of Object.entries(ceilings)) {
    for (const [lint, ceiling] of Object.entries(perFile)) {
      const count = counts.get(file)?.get(lint) ?? 0;
      if (count < ceiling) {
        errors.push(`${file}: ceiling for ${lint} is ${ceiling} but ${count} remain; `
          + 'ratchet it down with `node scripts/check-repo-policy.mjs --lower-ceilings`.');
      }
    }
  }
  return errors;
}

/** Ceilings lowered to the remaining counts; a ceiling is never raised. */
export function loweredCeilings(counts, ceilings) {
  const lowered = {};
  for (const [file, perFile] of Object.entries(ceilings)) {
    for (const [lint, ceiling] of Object.entries(perFile)) {
      const kept = Math.min(ceiling, counts.get(file)?.get(lint) ?? 0);
      if (kept > 0) (lowered[file] ??= {})[lint] = kept;
    }
  }
  return lowered;
}

/** True when `relativePath` is a non-test production Rust source file under `crates/<crate>/src/`. */
export function isProductionRustFile(relativePath) {
  if (!/^crates\/[^/]+\/src\/.+\.rs$/.test(relativePath)) return false;
  if (/(?:^|\/)tests(?:\/|\.rs$)/.test(relativePath) || /_tests\.rs$/.test(relativePath)) return false;
  return true;
}

function lineCount(source) {
  if (!source) return 0;
  return source.endsWith('\n') ? source.slice(0, -1).split('\n').length : source.split('\n').length;
}

/** Line counts for every production Rust file under `crates/<crate>/src/`. */
export async function countProductionRustLoc(root, files) {
  const counts = new Map();
  for (const file of files) {
    if (!isProductionRustFile(file)) continue;
    const text = await readFile(path.join(root, file), 'utf8');
    counts.set(file, lineCount(text));
  }
  return counts;
}

async function readLocCeilings(root) {
  let document;
  try {
    document = JSON.parse(await readFile(path.join(root, LOC_CEILINGS_PATH), 'utf8'));
  } catch (error) {
    if (error.code === 'ENOENT') return {};
    throw new Error(`${LOC_CEILINGS_PATH}: ${error.message}`);
  }
  if (
    document.format !== LOC_CEILINGS_FORMAT
    || document.version !== 1
    || document.max_default_loc !== MAX_PRODUCTION_RS_LOC
    || typeof document.ceilings !== 'object'
    || document.ceilings === null
    || Array.isArray(document.ceilings)
  ) {
    throw new Error(
      `${LOC_CEILINGS_PATH} must be {"format": "${LOC_CEILINGS_FORMAT}", "version": 1, "max_default_loc": ${MAX_PRODUCTION_RS_LOC}, "ceilings": {...}}`,
    );
  }
  for (const [file, ceiling] of Object.entries(document.ceilings)) {
    if (!Number.isInteger(ceiling) || ceiling <= MAX_PRODUCTION_RS_LOC) {
      throw new Error(`${LOC_CEILINGS_PATH}: ceiling for ${file} must be an integer > ${MAX_PRODUCTION_RS_LOC}`);
    }
  }
  return document.ceilings;
}

export function locCeilingDocument(ceilings) {
  const sorted = Object.fromEntries(
    Object.keys(ceilings).sort().map((file) => [file, ceilings[file]]),
  );
  return `${JSON.stringify({
    format: LOC_CEILINGS_FORMAT,
    version: 1,
    max_default_loc: MAX_PRODUCTION_RS_LOC,
    ceilings: sorted,
  }, null, 2)}\n`;
}

/** Fail closed on any new production `.rs` file > 1,500 LoC or any grandfathered monolith growing past its ceiling. */
export function locCeilingErrors(locCounts, locCeilings) {
  const errors = [];
  for (const [file, lines] of locCounts) {
    const grandfathered = locCeilings[file];
    const limit = grandfathered ?? MAX_PRODUCTION_RS_LOC;
    if (lines > limit) {
      if (grandfathered !== undefined) {
        errors.push(
          `${file}: ${lines} LoC exceeds legacy monolith ceiling ${limit}; decompose into <= ${MAX_PRODUCTION_RS_LOC}-LoC submodules instead of growing the monolith.`,
        );
      } else {
        errors.push(
          `${file}: ${lines} LoC exceeds max production Rust file limit of ${MAX_PRODUCTION_RS_LOC} LoC; split into cohesive submodules.`,
        );
      }
    }
  }
  return errors;
}

/** Lower grandfathered LoC ceilings to current line counts (removing files <= 1,500 LoC; never raising). */
export function loweredLocCeilings(locCounts, locCeilings) {
  const lowered = {};
  for (const [file, ceiling] of Object.entries(locCeilings)) {
    const current = locCounts.get(file);
    if (current === undefined) continue;
    const kept = Math.min(ceiling, current);
    if (kept > MAX_PRODUCTION_RS_LOC) lowered[file] = kept;
  }
  return lowered;
}

export async function languageBoundaryErrors(root, files) {
  const errors = files
    .filter((file) => SCRIPT_EXTENSIONS.has(path.extname(file)) && !ALLOWED_SCRIPT_ROOTS.some((prefix) => file.startsWith(prefix)))
    .map((file) => `${file}: the product is Rust; JavaScript and TypeScript are allowed only in planning tooling (${TOOLING_ROOTS.join(', ')}) or thin client SDKs (${THIN_SDK_ROOTS.join(', ')})`);
  const manifest = JSON.parse(await readFile(path.join(root, 'package.json'), 'utf8'));
  if (manifest.private !== true) errors.push('package.json: must stay "private": true (tooling, never a published package)');
  for (const field of RUNTIME_PACKAGE_FIELDS) {
    const value = manifest[field];
    const isEmpty = value === undefined || (typeof value === 'object' && value !== null && Object.keys(value).length === 0);
    if (!isEmpty) errors.push(`package.json: "${field}" declares a Node runtime; only devDependencies for planning tooling are allowed`);
  }
  return errors;
}

export async function credentialErrors(root, files) {
  const errors = [];
  for (const file of files) {
    const bytes = await readFile(path.join(root, file));
    if (bytes.includes(0)) continue;
    const lines = bytes.toString('utf8').split('\n');
    lines.forEach((line, index) => {
      for (const [name, pattern] of CREDENTIAL_PATTERNS) {
        if (pattern.test(line)) errors.push(`${file}:${index + 1}: looks like a ${name}; credentials never enter the repository`);
      }
    });
  }
  return errors;
}

async function main(argv) {
  const rootIndex = argv.indexOf('--root');
  const root = path.resolve(rootIndex >= 0 ? argv[rootIndex + 1] : path.join(path.dirname(fileURLToPath(import.meta.url)), '..'));
  const files = await repositoryFiles(root);
  const counts = await countSuppressions(root, files);
  const ceilings = await readCeilings(root);
  const locCounts = await countProductionRustLoc(root, files);
  const locCeilings = await readLocCeilings(root);
  if (argv.includes('--lower-ceilings')) {
    await writeFile(path.join(root, CEILINGS_PATH), ceilingDocument(loweredCeilings(counts, ceilings)));
    console.log(`Lowered ${CEILINGS_PATH} to the remaining suppressions.`);
    return 0;
  }
  if (argv.includes('--lower-loc-ceilings')) {
    await writeFile(path.join(root, LOC_CEILINGS_PATH), locCeilingDocument(loweredLocCeilings(locCounts, locCeilings)));
    console.log(`Lowered ${LOC_CEILINGS_PATH} to the remaining legacy monoliths.`);
    return 0;
  }
  const errors = [
    ...ceilingErrors(counts, ceilings),
    ...locCeilingErrors(locCounts, locCeilings),
    ...await languageBoundaryErrors(root, files),
    ...await credentialErrors(root, files),
  ];
  if (errors.length) {
    for (const error of errors) console.error(error);
    return 1;
  }
  const suppressions = [...counts.values()].flatMap((perFile) => [...perFile.values()]).reduce((sum, count) => sum + count, 0);
  const capped = new Set([...counts.values()].flatMap((perFile) => [...perFile.keys()]));
  const rustFiles = files.filter((file) => file.startsWith('crates/') && file.endsWith('.rs')).length;
  console.log(`Repository policy: ${rustFiles} Rust files, ${suppressions} bug-class suppressions within ceilings `
    + `(${BUG_CLASS_LINTS.size - capped.size} of ${BUG_CLASS_LINTS.size} lints banned), `
    + `${locCounts.size} production Rust files within LoC ceilings (${Object.keys(locCeilings).length} grandfathered monoliths), `
    + `${files.filter((file) => SCRIPT_EXTENSIONS.has(path.extname(file))).length} script files in tooling, `
    + `${files.length} files scanned for credentials.`);
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then((code) => { process.exitCode = code; }, (error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
