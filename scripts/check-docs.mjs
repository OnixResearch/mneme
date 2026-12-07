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

// Markdown documents are parsed once, by a CommonMark 0.31 block and inline
// parser that follows the reference implementation (commonmark.js) and adds
// GFM strikethrough and footnote-label exclusion. The checker reads three
// things from a parsed document: the destinations of inline links, images and
// link reference definitions; the heading IDs GitHub assigns; and the source
// with code block lines blanked, for prose checks.

// HTML character references. Named references outside this table (HTML 4's
// set plus `apos`, `check` and `cross`) are left undecoded, and a heading that
// uses one cannot vouch for its anchor.
const namedEntities = new Map();
const addEntities = (names, first) => names.split(' ').forEach((name, index) => namedEntities.set(name, String.fromCodePoint(first + index)));
addEntities('nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 '
  + 'acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring '
  + 'AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times '
  + 'Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave '
  + 'eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute '
  + 'ucirc uuml yacute thorn yuml', 0xa0);
addEntities('Alpha Beta Gamma Delta Epsilon Zeta Eta Theta Iota Kappa Lambda Mu Nu Xi Omicron Pi Rho', 0x391);
addEntities('Sigma Tau Upsilon Phi Chi Psi Omega', 0x3a3);
addEntities('alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigmaf sigma tau '
  + 'upsilon phi chi psi omega', 0x3b1);
for (const [name, code] of Object.entries({
  quot: 0x22, amp: 0x26, apos: 0x27, lt: 0x3c, gt: 0x3e, OElig: 0x152, oelig: 0x153, Scaron: 0x160, scaron: 0x161,
  Yuml: 0x178, fnof: 0x192, circ: 0x2c6, tilde: 0x2dc, thetasym: 0x3d1, upsih: 0x3d2, piv: 0x3d6, ensp: 0x2002,
  emsp: 0x2003, thinsp: 0x2009, zwnj: 0x200c, zwj: 0x200d, lrm: 0x200e, rlm: 0x200f, ndash: 0x2013, mdash: 0x2014,
  lsquo: 0x2018, rsquo: 0x2019, sbquo: 0x201a, ldquo: 0x201c, rdquo: 0x201d, bdquo: 0x201e, dagger: 0x2020,
  Dagger: 0x2021, bull: 0x2022, hellip: 0x2026, permil: 0x2030, prime: 0x2032, Prime: 0x2033, lsaquo: 0x2039,
  rsaquo: 0x203a, oline: 0x203e, frasl: 0x2044, euro: 0x20ac, image: 0x2111, weierp: 0x2118, real: 0x211c,
  trade: 0x2122, alefsym: 0x2135, larr: 0x2190, uarr: 0x2191, rarr: 0x2192, darr: 0x2193, harr: 0x2194,
  crarr: 0x21b5, lArr: 0x21d0, uArr: 0x21d1, rArr: 0x21d2, dArr: 0x21d3, hArr: 0x21d4, forall: 0x2200,
  part: 0x2202, exist: 0x2203, empty: 0x2205, nabla: 0x2207, isin: 0x2208, notin: 0x2209, ni: 0x220b, prod: 0x220f,
  sum: 0x2211, minus: 0x2212, lowast: 0x2217, radic: 0x221a, prop: 0x221d, infin: 0x221e, ang: 0x2220, and: 0x2227,
  or: 0x2228, cap: 0x2229, cup: 0x222a, int: 0x222b, there4: 0x2234, sim: 0x223c, cong: 0x2245, asymp: 0x2248,
  ne: 0x2260, equiv: 0x2261, le: 0x2264, ge: 0x2265, sub: 0x2282, sup: 0x2283, nsub: 0x2284, sube: 0x2286,
  supe: 0x2287, oplus: 0x2295, otimes: 0x2297, perp: 0x22a5, sdot: 0x22c5, lceil: 0x2308, rceil: 0x2309,
  lfloor: 0x230a, rfloor: 0x230b, loz: 0x25ca, spades: 0x2660, clubs: 0x2663, hearts: 0x2665, diams: 0x2666,
  check: 0x2713, cross: 0x2717, lang: 0x27e8, rang: 0x27e9,
})) namedEntities.set(name, String.fromCodePoint(code));

// The decoded text of a character reference, or null for an unknown name.
function decodeEntity(entity) {
  if (entity[1] !== '#') return namedEntities.get(entity.slice(1, -1)) ?? null;
  const code = /^&#[xX]/.test(entity) ? Number.parseInt(entity.slice(3, -1), 16) : Number.parseInt(entity.slice(2, -1), 10);
  return code === 0 || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff) ? '\uFFFD' : String.fromCodePoint(code);
}
const reEscapable = /[!-/:-@[-`{-~]/;
const reEntityOrEscape = /\\[!-/:-@[-`{-~]|&(?:#[xX][0-9a-fA-F]{1,6}|#[0-9]{1,7}|[A-Za-z][A-Za-z0-9]{1,31});/g;
const unescapeString = (text) => text.replace(reEntityOrEscape, (match) => (match[0] === '\\' ? match[1] : decodeEntity(match) ?? match));

const TAGNAME = '[A-Za-z][A-Za-z0-9-]*';
const ATTRIBUTE = '(?:\\s+[a-zA-Z_:][a-zA-Z0-9:._-]*(?:\\s*=\\s*(?:[^"\'=<>`\\x00-\\x20]+|\'[^\']*\'|"[^"]*"))?)';
const OPENTAG = `<${TAGNAME}${ATTRIBUTE}*\\s*/?>`;
const CLOSETAG = `</${TAGNAME}\\s*[>]`;
const reHtmlTag = new RegExp(`(?:${OPENTAG}|${CLOSETAG}|<!-->|<!--->|<!--[\\s\\S]*?-->|[<][?][\\s\\S]*?[?][>]|<![A-Za-z]+[^>]*>|<!\\[CDATA\\[[\\s\\S]*?\\]\\]>)`, 'iy');
const reHtmlBlockOpen = [
  null,
  /^<(?:script|pre|textarea|style)(?:\s|>|$)/i,
  /^<!--/,
  /^<[?]/,
  /^<![A-Za-z]/,
  /^<!\[CDATA\[/,
  /^<[/]?(?:address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h[123456]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|nav|noframes|ol|optgroup|option|p|param|search|section|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul)(?:\s|[/]?[>]|$)/i,
  new RegExp(`^(?:${OPENTAG}|${CLOSETAG})\\s*$`, 'i'),
];
const reHtmlBlockClose = [null, /<\/(?:script|pre|textarea|style)>/i, /-->/, /\?>/, />/, /\]\]>/];

// Inline syntax read at a position (sticky regular expressions).
const reLinkLabel = /\[(?:[^\\[\]]|\\[\s\S]){0,1000}\]/y;
const reLinkTitle = /"(?:\\[\s\S]|[^\\"\x00])*"|'(?:\\[\s\S]|[^\\'\x00])*'|\((?:\\[\s\S]|[^\\()\x00])*\)/y;
const reLinkDestinationBraces = /<(?:[^<>\n\\\x00]|\\[\s\S])*>/y;
const reSpnl = /[ \t]*(?:\n[ \t]*)?/y;
const reLineEnd = /[ \t]*(?:\n|$)/y;
const reEntityHere = /&(?:#[xX][0-9a-fA-F]{1,6}|#[0-9]{1,7}|[A-Za-z][A-Za-z0-9]{1,31});/y;
const reAutolink = /<[A-Za-z][A-Za-z0-9.+-]{1,31}:[^<>\x00-\x20]*>/y;
const reEmailAutolink = /<[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*>/y;
const reSpecialChar = /[\n\\`*_~[\]!<&]/g;

function matchAt(state, regex) {
  regex.lastIndex = state.pos;
  const match = regex.exec(state.subject);
  if (!match) return null;
  state.pos = regex.lastIndex;
  return match[0];
}

const linkLabelLength = (state) => {
  const label = matchAt(state, reLinkLabel);
  return label === null ? 0 : label.length;
};
const normalizeLabel = (label) => label.slice(1, -1).replace(/^[ \t\r\n]+|[ \t\r\n]+$/g, '').replace(/[ \t\r\n]+/g, ' ').toLowerCase().toUpperCase();

function parseLinkDestination(state) {
  const braced = matchAt(state, reLinkDestinationBraces);
  if (braced !== null) return unescapeString(braced.slice(1, -1));
  const { subject } = state;
  if (subject[state.pos] === '<') return null;
  const start = state.pos;
  let depth = 0;
  while (state.pos < subject.length) {
    const char = subject[state.pos];
    if (char === '\\' && reEscapable.test(subject[state.pos + 1] ?? '')) state.pos += 2;
    else if (char === '(') { state.pos++; depth++; }
    else if (char === ')') {
      if (depth < 1) break;
      state.pos++;
      depth--;
    } else if (/[\x00-\x20\x7f]/.test(char)) break;
    else state.pos++;
  }
  if ((state.pos === start && subject[state.pos] !== ')') || depth !== 0) {
    state.pos = start;
    return null;
  }
  return unescapeString(subject.slice(start, state.pos));
}

// A link reference definition at the start of `subject`: records it and
// returns the characters it spans, or 0. GFM footnote definitions `[^x]:` are
// not link reference definitions.
function parseReference(subject, references, definitions) {
  const state = { subject, pos: 0 };
  const labelLength = linkLabelLength(state);
  if (!labelLength || subject[state.pos] !== ':' || subject[1] === '^') return 0;
  state.pos++;
  matchAt(state, reSpnl);
  const destination = parseLinkDestination(state);
  if (destination === null) return 0;
  const beforeTitle = state.pos;
  matchAt(state, reSpnl);
  const title = state.pos === beforeTitle ? null : matchAt(state, reLinkTitle);
  if (title === null || matchAt(state, reLineEnd) === null) {
    state.pos = beforeTitle;
    if (matchAt(state, reLineEnd) === null) return 0;
  }
  const label = normalizeLabel(subject.slice(0, labelLength));
  if (!label) return 0;
  if (!references.has(label)) references.set(label, destination);
  definitions.push(destination);
  return state.pos;
}

const isUnicodeWhitespace = (char) => /^[\t\n\f\r \p{Zs}]$/u.test(char);
const isPunctuation = (char) => /^[\p{P}\p{S}]$/u.test(char);
function charBefore(subject, index) {
  const low = subject.charCodeAt(index - 1);
  const high = subject.charCodeAt(index - 2);
  return low >= 0xdc00 && low <= 0xdfff && high >= 0xd800 && high <= 0xdbff ? subject.slice(index - 2, index) : subject[index - 1];
}

// Start positions of the maximal backtick runs of each length, scanned once
// so that finding the closer of every code span is linear overall.
function backtickRuns(subject) {
  const runs = new Map();
  for (const match of subject.matchAll(/`+/g)) {
    if (!runs.has(match[0].length)) runs.set(match[0].length, { starts: [], cursor: 0 });
    runs.get(match[0].length).starts.push(match.index);
  }
  return runs;
}
function closingRun(runs, length, from) {
  const entry = runs.get(length);
  if (!entry) return -1;
  while (entry.cursor < entry.starts.length && entry.starts[entry.cursor] < from) entry.cursor++;
  return entry.cursor < entry.starts.length ? entry.starts[entry.cursor] : -1;
}

function removeDelimiter(state, delimiter) {
  if (delimiter.prev) delimiter.prev.next = delimiter.next;
  if (delimiter.next) delimiter.next.prev = delimiter.prev;
  else state.delimiters = delimiter.prev;
}

// CommonMark's process-emphasis procedure; `~` runs follow cmark-gfm's
// strikethrough extension, which pairs only runs of equal length. A matched
// delimiter loses the characters it used; whatever remains renders as text.
function processEmphasis(state, stackBottom) {
  const openersBottom = new Map();
  let closer = state.delimiters;
  while (closer !== null && closer.prev !== stackBottom) closer = closer.prev;
  while (closer !== null) {
    if (!closer.canClose) {
      closer = closer.next;
      continue;
    }
    const key = `${closer.char}${closer.canOpen ? 3 : 0}${closer.origCount % 3}`;
    let opener = closer.prev;
    let found = false;
    while (opener !== null && opener !== stackBottom && opener !== openersBottom.get(key)) {
      const oddMatch = (closer.canOpen || opener.canClose) && closer.origCount % 3 !== 0
        && (opener.origCount + closer.origCount) % 3 === 0;
      if (opener.char === closer.char && opener.canOpen && !oddMatch) {
        found = true;
        break;
      }
      opener = opener.prev;
    }
    const oldCloser = closer;
    if (!found) {
      closer = closer.next;
      openersBottom.set(key, oldCloser.prev);
      if (!oldCloser.canOpen) removeDelimiter(state, oldCloser);
      continue;
    }
    if (closer.char === '~' && opener.count !== closer.count) {
      closer = closer.next;
      continue;
    }
    const used = closer.char === '~' ? closer.count : closer.count >= 2 && opener.count >= 2 ? 2 : 1;
    opener.count -= used;
    closer.count -= used;
    opener.next = closer;
    closer.prev = opener;
    if (opener.count === 0) removeDelimiter(state, opener);
    if (closer.count === 0) {
      closer = closer.next;
      removeDelimiter(state, oldCloser);
    }
  }
  while (state.delimiters !== null && state.delimiters !== stackBottom) removeDelimiter(state, state.delimiters);
}

function pushText(state, text, kind) {
  const node = { text, kind };
  state.nodes.push(node);
  return node;
}

function addBracket(state, node, index, image) {
  if (state.brackets) state.brackets.bracketAfter = true;
  state.brackets = { node, index, image, active: true, bracketAfter: false, prev: state.brackets, previousDelimiter: state.delimiters };
}

// `]`: close the innermost bracket as an inline link, a full, collapsed or
// shortcut reference link, or else leave it as text. A link deactivates the
// `[` openers before it, so a link label never contains another link; an
// image label may.
function closeBracket(state, references) {
  const { subject } = state;
  const afterClose = ++state.pos;
  const opener = state.brackets;
  if (!opener || !opener.active) {
    if (opener) state.brackets = opener.prev;
    pushText(state, ']');
    return;
  }
  let destination = null;
  let matched = false;
  if (subject[state.pos] === '(') {
    state.pos++;
    matchAt(state, reSpnl);
    const target = parseLinkDestination(state);
    if (target !== null) {
      matchAt(state, reSpnl);
      if (/[ \t\n]/.test(subject[state.pos - 1])) matchAt(state, reLinkTitle);
      matchAt(state, reSpnl);
      if (subject[state.pos] === ')') {
        state.pos++;
        matched = true;
        destination = target;
      }
    }
    if (!matched) state.pos = afterClose;
  }
  if (!matched) {
    const beforeLabel = state.pos;
    const labelLength = linkLabelLength(state);
    let label = null;
    if (labelLength > 2) label = subject.slice(beforeLabel, beforeLabel + labelLength);
    else if (!opener.bracketAfter) label = subject.slice(opener.index, afterClose);
    if (labelLength === 0) state.pos = afterClose;
    matched = label !== null && references.has(normalizeLabel(label));
  }
  state.brackets = opener.prev;
  if (!matched) {
    state.pos = afterClose;
    pushText(state, ']');
    return;
  }
  opener.node.text = '';
  processEmphasis(state, opener.previousDelimiter);
  if (!opener.image) {
    for (let bracket = state.brackets; bracket; bracket = bracket.prev) if (!bracket.image) bracket.active = false;
  }
  if (destination !== null) state.destinations.push(destination);
}

function handleDelimiters(state, char) {
  const { subject } = state;
  const start = state.pos;
  let end = start;
  while (subject[end] === char) end++;
  const count = end - start;
  const before = start === 0 ? '\n' : charBefore(subject, start);
  const after = end >= subject.length ? '\n' : String.fromCodePoint(subject.codePointAt(end));
  const left = !isUnicodeWhitespace(after) && (!isPunctuation(after) || isUnicodeWhitespace(before) || isPunctuation(before));
  const right = !isUnicodeWhitespace(before) && (!isPunctuation(before) || isUnicodeWhitespace(after) || isPunctuation(after));
  const canOpen = char === '_' ? left && (!right || isPunctuation(before)) : left;
  const canClose = char === '_' ? right && (!left || isPunctuation(after)) : right;
  const node = pushText(state, char.repeat(count));
  state.pos = end;
  if (!(canOpen || canClose) || (char === '~' && count > 2)) return;
  node.delimiter = { char, count, origCount: count, canOpen, canClose, prev: state.delimiters, next: null };
  if (state.delimiters) state.delimiters.next = node.delimiter;
  state.delimiters = node.delimiter;
}

// The plain text GitHub renders for a block's inline content, the
// destinations of its inline links and images, and any character references
// it could not decode. Code spans keep their contents, links and images their
// label, autolinks their address; raw HTML and the delimiters of emphasis,
// strong emphasis and strikethrough render no text.
function parseInline(subject, references) {
  const state = { subject, pos: 0, nodes: [], delimiters: null, brackets: null, destinations: [], unknownEntities: [] };
  const ticks = backtickRuns(subject);
  while (state.pos < subject.length) {
    const char = subject[state.pos];
    if (char === '\n') {
      const last = state.nodes.at(-1);
      if (last && last.kind === undefined && !last.delimiter) last.text = last.text.replace(/ +$/, '');
      pushText(state, '\n');
      state.pos++;
      while (subject[state.pos] === ' ') state.pos++;
    } else if (char === '\\') {
      const next = subject[state.pos + 1];
      if (next === '\n') pushText(state, '\n', 'break');
      else if (next !== undefined && reEscapable.test(next)) pushText(state, next, 'escaped');
      else pushText(state, '\\');
      state.pos += next === '\n' || (next !== undefined && reEscapable.test(next)) ? 2 : 1;
    } else if (char === '`') {
      let end = state.pos;
      while (subject[end] === '`') end++;
      const close = closingRun(ticks, end - state.pos, end);
      if (close < 0) {
        pushText(state, subject.slice(state.pos, end), 'escaped');
        state.pos = end;
        continue;
      }
      let code = subject.slice(end, close).replace(/\n/g, ' ');
      if (code.length >= 2 && code[0] === ' ' && code.at(-1) === ' ' && /[^ ]/.test(code)) code = code.slice(1, -1);
      pushText(state, code, 'code');
      state.pos = close + (end - state.pos);
    } else if (char === '*' || char === '_' || char === '~') {
      handleDelimiters(state, char);
    } else if (char === '[') {
      addBracket(state, pushText(state, '['), state.pos, false);
      state.pos++;
    } else if (char === '!' && subject[state.pos + 1] === '[') {
      addBracket(state, pushText(state, '!['), state.pos + 1, true);
      state.pos += 2;
    } else if (char === ']') {
      closeBracket(state, references);
    } else if (char === '<') {
      const autolink = matchAt(state, reAutolink) ?? matchAt(state, reEmailAutolink);
      if (autolink !== null) pushText(state, autolink.slice(1, -1), 'code');
      else if (matchAt(state, reHtmlTag) === null) {
        pushText(state, '<');
        state.pos++;
      }
    } else if (char === '&') {
      const entity = matchAt(state, reEntityHere);
      const decoded = entity === null ? null : decodeEntity(entity);
      if (entity === null) {
        pushText(state, '&');
        state.pos++;
      } else if (decoded === null) {
        state.unknownEntities.push(entity);
        pushText(state, entity, 'escaped');
      } else {
        pushText(state, decoded, 'escaped');
      }
    } else {
      reSpecialChar.lastIndex = state.pos + 1;
      const next = reSpecialChar.exec(subject);
      const end = next ? next.index : subject.length;
      pushText(state, subject.slice(state.pos, end));
      state.pos = end;
    }
  }
  processEmphasis(state, null);
  const text = state.nodes.map((node) => (node.delimiter ? node.delimiter.char.repeat(node.delimiter.count) : node.text)).join('');
  return { text, destinations: state.destinations, unknownEntities: state.unknownEntities };
}

const CODE_INDENT = 4;
const isSpaceOrTab = (char) => char === ' ' || char === '\t';
const reMaybeSpecial = /[#`~*+_=<>0-9-]/;
const reNonSpace = /[^ \t\f\v\r\n]/;
const reATXHeadingMarker = /^#{1,6}(?:[ \t]+|$)/;
const reCodeFence = /^`{3,}(?!.*`)|^~{3,}/;
// CommonMark §4.5: a closing fence is a run of the opening character at least
// as long as the opening run, followed only by spaces and tabs.
const reClosingCodeFence = /^(?:`{3,}|~{3,})(?=[ \t]*$)/;
const reSetextHeadingLine = /^(?:=+|-+)[ \t]*$/;
const reThematicBreak = /^(?:\*[ \t]*){3,}$|^(?:_[ \t]*){3,}$|^(?:-[ \t]*){3,}$/;
const reBulletListMarker = /^[*+-]/;
const reOrderedListMarker = /^(\d{1,9})([.)])/;
const canContain = (parent, child) => (parent === 'list' ? child === 'item'
  : (parent === 'document' || parent === 'blockquote' || parent === 'item') && child !== 'item');
const acceptsLines = (type) => type === 'paragraph' || type === 'code' || type === 'html';
const listsMatch = (list, item) => list.listType === item.listType && list.delimiter === item.delimiter
  && list.bulletChar === item.bulletChar;

// Block starts in CommonMark's precedence order. Each returns 0 when the line
// does not start that block, 1 for a container and 2 for a leaf.
const blockStarts = [
  (p) => {
    if (p.indented || p.line[p.nextNonspace] !== '>') return 0;
    p.advanceNextNonspace();
    p.advanceOffset(1, false);
    if (isSpaceOrTab(p.line[p.offset])) p.advanceOffset(1, true);
    p.closeUnmatchedBlocks();
    p.addChild('blockquote');
    return 1;
  },
  (p) => {
    const match = !p.indented && p.line.slice(p.nextNonspace).match(reATXHeadingMarker);
    if (!match) return 0;
    p.advanceNextNonspace();
    p.advanceOffset(match[0].length, false);
    p.closeUnmatchedBlocks();
    p.addChild('heading').content = p.line.slice(p.offset).replace(/^[ \t]*#+[ \t]*$/, '').replace(/[ \t]+#+[ \t]*$/, '');
    p.advanceOffset(p.line.length - p.offset, false);
    return 2;
  },
  (p) => {
    const match = !p.indented && p.line.slice(p.nextNonspace).match(reCodeFence);
    if (!match) return 0;
    p.closeUnmatchedBlocks();
    Object.assign(p.addChild('code'), { fenced: true, fenceChar: match[0][0], fenceLength: match[0].length, fenceOffset: p.indent });
    p.advanceNextNonspace();
    p.advanceOffset(match[0].length, false);
    return 2;
  },
  (p, container) => {
    if (p.indented || p.line[p.nextNonspace] !== '<') return 0;
    const rest = p.line.slice(p.nextNonspace);
    const lazy = !p.allClosed && !p.blank && p.tip.type === 'paragraph';
    for (let type = 1; type <= 7; type++) {
      if (reHtmlBlockOpen[type].test(rest) && (type < 7 || (container.type !== 'paragraph' && !lazy))) {
        p.closeUnmatchedBlocks();
        p.addChild('html').htmlType = type;
        return 2;
      }
    }
    return 0;
  },
  (p, container) => {
    const match = !p.indented && container.type === 'paragraph' && p.line.slice(p.nextNonspace).match(reSetextHeadingLine);
    if (!match) return 0;
    p.closeUnmatchedBlocks();
    container.content = p.stripDefinitions(container.content);
    if (!container.content) return 0;
    const heading = { type: 'heading', parent: container.parent, children: [], open: true, content: container.content };
    const siblings = container.parent.children;
    siblings[siblings.indexOf(container)] = heading;
    p.tip = heading;
    p.advanceOffset(p.line.length - p.offset, false);
    return 2;
  },
  (p) => {
    if (p.indented || !reThematicBreak.test(p.line.slice(p.nextNonspace))) return 0;
    p.closeUnmatchedBlocks();
    p.addChild('thematic');
    p.advanceOffset(p.line.length - p.offset, false);
    return 2;
  },
  (p, container) => {
    if (p.indented && container.type !== 'list') return 0;
    const data = p.parseListMarker(container);
    if (!data) return 0;
    p.closeUnmatchedBlocks();
    if (p.tip.type !== 'list' || !listsMatch(p.tip, data)) Object.assign(p.addChild('list'), data);
    Object.assign(p.addChild('item'), data);
    return 1;
  },
  (p) => {
    if (!p.indented || p.tip.type === 'paragraph' || p.blank) return 0;
    p.advanceOffset(CODE_INDENT, true);
    p.closeUnmatchedBlocks();
    p.addChild('code');
    return 2;
  },
];

// The CommonMark block structure of a document (commonmark.js's algorithm):
// container blocks, paragraphs and headings with their raw inline content,
// link reference definitions, and which source lines belong to code blocks.
class BlockParser {
  document = { type: 'document', parent: null, children: [], open: true };
  tip = this.document;
  oldtip = this.document;
  references = new Map();
  definitions = [];
  codeLines = new Set();
  lineNumber = -1;

  parse(text) {
    const lines = text.split(/\r\n|\n|\r/);
    if (lines.at(-1) === '') lines.pop();
    for (const line of lines) this.incorporateLine(line);
    while (this.tip) this.finalize(this.tip);
    return this;
  }

  incorporateLine(line) {
    this.line = line.replace(/\0/g, '\uFFFD');
    this.lineNumber++;
    this.offset = 0;
    this.column = 0;
    this.blank = false;
    this.partiallyConsumedTab = false;
    this.oldtip = this.tip;
    let container = this.document;
    for (let child = container.children.at(-1); child?.open; child = container.children.at(-1)) {
      container = child;
      this.findNextNonspace();
      const result = this.continueBlock(container);
      if (result === 2) return;
      if (result === 1) {
        container = container.parent;
        break;
      }
    }
    this.allClosed = container === this.oldtip;
    this.lastMatchedContainer = container;
    let matchedLeaf = container.type !== 'paragraph' && acceptsLines(container.type);
    while (!matchedLeaf) {
      this.findNextNonspace();
      if (!this.indented && !reMaybeSpecial.test(this.line[this.nextNonspace] ?? '')) {
        this.advanceNextNonspace();
        break;
      }
      let result = 0;
      for (const start of blockStarts) if ((result = start(this, container))) break;
      if (!result) {
        this.advanceNextNonspace();
        break;
      }
      container = this.tip;
      matchedLeaf = result === 2;
    }
    if (!this.allClosed && !this.blank && this.tip.type === 'paragraph') {
      this.addLine();
      return;
    }
    this.closeUnmatchedBlocks();
    if (acceptsLines(container.type)) {
      this.addLine();
      if (container.type === 'code') this.codeLines.add(this.lineNumber);
      if (container.type === 'html' && container.htmlType <= 5
        && reHtmlBlockClose[container.htmlType].test(this.line.slice(this.offset))) this.finalize(container);
    } else if (this.offset < this.line.length && !this.blank) {
      this.addChild('paragraph');
      this.advanceNextNonspace();
      this.addLine();
    }
  }

  // 0: the line continues `container`; 1: it does not; 2: it closed a fence.
  continueBlock(container) {
    const { line } = this;
    switch (container.type) {
      case 'blockquote':
        if (this.indented || line[this.nextNonspace] !== '>') return 1;
        this.advanceNextNonspace();
        this.advanceOffset(1, false);
        if (isSpaceOrTab(line[this.offset])) this.advanceOffset(1, true);
        return 0;
      case 'item':
        if (this.blank) {
          if (!container.children.length) return 1;
          this.advanceNextNonspace();
        } else if (this.indent >= container.markerOffset + container.padding) {
          this.advanceOffset(container.markerOffset + container.padding, true);
        } else {
          return 1;
        }
        return 0;
      case 'heading':
      case 'thematic':
        return 1;
      case 'code':
        if (container.fenced) {
          const match = this.indent <= 3 && line[this.nextNonspace] === container.fenceChar
            && line.slice(this.nextNonspace).match(reClosingCodeFence);
          if (match && match[0].length >= container.fenceLength) {
            this.codeLines.add(this.lineNumber);
            this.finalize(container);
            return 2;
          }
          for (let skip = container.fenceOffset; skip > 0 && isSpaceOrTab(line[this.offset]); skip--) this.advanceOffset(1, true);
          return 0;
        }
        if (this.indent >= CODE_INDENT) this.advanceOffset(CODE_INDENT, true);
        else if (this.blank) this.advanceNextNonspace();
        else return 1;
        return 0;
      case 'html':
        return this.blank && (container.htmlType === 6 || container.htmlType === 7) ? 1 : 0;
      case 'paragraph':
        return this.blank ? 1 : 0;
      default:
        return 0;
    }
  }

  findNextNonspace() {
    let index = this.offset;
    let column = this.column;
    for (; index < this.line.length; index++) {
      if (this.line[index] === ' ') column++;
      else if (this.line[index] === '\t') column += 4 - (column % 4);
      else break;
    }
    this.blank = index >= this.line.length;
    this.nextNonspace = index;
    this.nextNonspaceColumn = column;
    this.indent = column - this.column;
    this.indented = this.indent >= CODE_INDENT;
  }

  advanceNextNonspace() {
    this.offset = this.nextNonspace;
    this.column = this.nextNonspaceColumn;
    this.partiallyConsumedTab = false;
  }

  // Advance `count` characters, or `count` columns when a tab may be only
  // partly consumed.
  advanceOffset(count, columns) {
    while (count > 0 && this.offset < this.line.length) {
      if (this.line[this.offset] === '\t') {
        const toTab = 4 - (this.column % 4);
        if (columns) {
          this.partiallyConsumedTab = toTab > count;
          const advance = Math.min(toTab, count);
          this.column += advance;
          if (!this.partiallyConsumedTab) this.offset++;
          count -= advance;
        } else {
          this.partiallyConsumedTab = false;
          this.column += toTab;
          this.offset++;
          count--;
        }
      } else {
        this.partiallyConsumedTab = false;
        this.offset++;
        this.column++;
        count--;
      }
    }
  }

  parseListMarker(container) {
    if (this.indent >= 4) return null;
    const rest = this.line.slice(this.nextNonspace);
    const data = { markerOffset: this.indent };
    let match = rest.match(reBulletListMarker);
    if (match) Object.assign(data, { listType: 'bullet', bulletChar: match[0] });
    else if ((match = rest.match(reOrderedListMarker)) && (container.type !== 'paragraph' || Number(match[1]) === 1)) {
      Object.assign(data, { listType: 'ordered', delimiter: match[2] });
    } else return null;
    const next = this.line[this.nextNonspace + match[0].length];
    if (next !== undefined && !isSpaceOrTab(next)) return null;
    // An item interrupting a paragraph cannot start blank.
    if (container.type === 'paragraph' && !reNonSpace.test(this.line.slice(this.nextNonspace + match[0].length))) return null;
    this.advanceNextNonspace();
    this.advanceOffset(match[0].length, true);
    const spacesStartColumn = this.column;
    const spacesStartOffset = this.offset;
    do this.advanceOffset(1, true);
    while (this.column - spacesStartColumn < 5 && isSpaceOrTab(this.line[this.offset]));
    const blankItem = this.offset >= this.line.length;
    const spacesAfterMarker = this.column - spacesStartColumn;
    if (spacesAfterMarker >= 5 || spacesAfterMarker < 1 || blankItem) {
      data.padding = match[0].length + 1;
      this.column = spacesStartColumn;
      this.offset = spacesStartOffset;
      this.partiallyConsumedTab = false;
      if (isSpaceOrTab(this.line[this.offset])) this.advanceOffset(1, true);
    } else {
      data.padding = match[0].length + spacesAfterMarker;
    }
    return data;
  }

  addLine() {
    if (this.partiallyConsumedTab) {
      this.offset++;
      this.tip.content += ' '.repeat(4 - (this.column % 4));
    }
    this.tip.content += `${this.line.slice(this.offset)}\n`;
  }

  addChild(type) {
    while (!canContain(this.tip.type, type)) this.finalize(this.tip);
    const node = { type, parent: this.tip, children: [], open: true, content: '' };
    this.tip.children.push(node);
    this.tip = node;
    return node;
  }

  closeUnmatchedBlocks() {
    if (this.allClosed) return;
    while (this.oldtip !== this.lastMatchedContainer) {
      const parent = this.oldtip.parent;
      this.finalize(this.oldtip);
      this.oldtip = parent;
    }
    this.allClosed = true;
  }

  finalize(block) {
    block.open = false;
    if (block.type === 'paragraph') block.content = this.stripDefinitions(block.content);
    this.tip = block.parent;
  }

  // Link reference definitions open a paragraph; they apply document-wide.
  stripDefinitions(content) {
    let consumed;
    while (content[0] === '[' && (consumed = parseReference(content, this.references, this.definitions))) {
      content = content.slice(consumed);
    }
    return content;
  }
}

// github-slugger@2.0.0: lowercase, then delete every character of the
// Unicode categories No, Pd, Ps, Pe, Pi, Pf, Po, S, Cc, Cf, Co, Cn and Z
// except alphabetic ones, `-` and space; then turn each space into `-`.
// Letters, marks, Nd and Nl numbers and connector punctuation (`_`, `‿`)
// survive.
const sluggerStrip = /[[\p{No}\p{Pd}\p{Ps}\p{Pe}\p{Pi}\p{Pf}\p{Po}\p{S}\p{Cc}\p{Cf}\p{Co}\p{Cn}\p{Z}]--[\p{Alphabetic}\- ]]/gv;
const slug = (text) => text.toLowerCase().replace(sluggerStrip, '').replace(/ /g, '-');

// Each distinct Markdown source is parsed once; link validation and prose
// checks reuse the result.
const parsedMarkdown = new Map();
function markdownDocument(text) {
  if (parsedMarkdown.has(text)) return parsedMarkdown.get(text);
  const blocks = new BlockParser().parse(text);
  const links = [];
  // github-slugger's Slugger: a repeated slug takes the next `-N` suffix not
  // already issued in the document, so headings `A`, `A-1`, `A` become `a`,
  // `a-1`, `a-2`.
  const occurrences = new Map();
  const ids = new Set();
  const uncertain = new Map();
  const pending = [blocks.document];
  while (pending.length) {
    const node = pending.pop();
    pending.push(...[...node.children].reverse());
    if (node.type !== 'heading' && node.type !== 'paragraph') continue;
    const inline = parseInline(node.content.trim(), blocks.references);
    links.push(...inline.destinations);
    if (node.type !== 'heading') continue;
    const base = slug(inline.text);
    let id = base;
    while (occurrences.has(id)) {
      occurrences.set(base, occurrences.get(base) + 1);
      id = `${base}-${occurrences.get(base)}`;
    }
    occurrences.set(id, 0);
    if (inline.unknownEntities.length) uncertain.set(id, inline.unknownEntities);
    else ids.add(id);
  }
  const prose = text.split(/\r\n|\n|\r/).map((line, index) => (blocks.codeLines.has(index) ? '' : line)).join('\n');
  const document = { links, definitions: blocks.definitions, ids, uncertain, prose };
  parsedMarkdown.set(text, document);
  return document;
}

// Markdown source with every code block line blanked and line numbers kept.
const withoutCode = (text) => markdownDocument(text).prose;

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
  const document = markdownDocument(markdown);
  for (const target of [...document.links, ...document.definitions]) {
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
    } else if (anchor && texts.has(destination)) {
      const { ids, uncertain } = markdownDocument(texts.get(destination));
      if (uncertain.has(anchor)) {
        fail(`${relative(file)}: Markdown anchor ${target} comes from a heading with undecoded character references ${uncertain.get(anchor).join(' ')}`);
      } else if (!ids.has(anchor)) {
        fail(`${relative(file)}: missing Markdown anchor ${target}`);
      }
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
  const prose = file.endsWith('.md') ? withoutCode(text) : text;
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
  const prose = withoutCode(await read(file));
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
