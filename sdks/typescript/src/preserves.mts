// Strict lossless codec for `mneme.preserves-tagged-json` version 1.
// Mirrors `mneme-core/src/transport.rs` with zero runtime dependencies.

export const TRANSPORT_FORMAT = 'mneme.preserves-tagged-json' as const;
export const TRANSPORT_VERSION = 1 as const;
export const MAX_DEPTH = 32;
export const MAX_INTEGER_DIGITS = 9864;

const LOWER_HEX_16 = /^[0-9a-f]{16}$/;
const LOWER_HEX_32 = /^[0-9a-f]{32}$/;
const DECIMAL_INT = /^-?(?:0|[1-9][0-9]*)$/;
const SCOPE_CLASSES = new Set(['user', 'workspace', 'project', 'agent', 'task', 'hypothesis']);

export class PreservesError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'PreservesError';
  }
}

export type PreservesValue =
  | { readonly kind: 'bool'; readonly value: boolean }
  | { readonly kind: 'double'; readonly bitsHex: string }
  | { readonly kind: 'int'; readonly value: bigint }
  | { readonly kind: 'string'; readonly value: string }
  | { readonly kind: 'symbol'; readonly value: string }
  | { readonly kind: 'bytes'; readonly value: Uint8Array }
  | { readonly kind: 'record'; readonly label: PreservesValue; readonly fields: readonly PreservesValue[] }
  | { readonly kind: 'sequence'; readonly items: readonly PreservesValue[] }
  | { readonly kind: 'set'; readonly items: readonly PreservesValue[] }
  | { readonly kind: 'dictionary'; readonly entries: readonly (readonly [PreservesValue, PreservesValue])[] }
  | { readonly kind: 'embedded'; readonly value: PreservesValue };

export interface TaggedDocument {
  readonly format: typeof TRANSPORT_FORMAT;
  readonly version: typeof TRANSPORT_VERSION;
  readonly value: Record<string, unknown>;
}

export function boolVal(value: boolean): PreservesValue {
  return { kind: 'bool', value };
}

export function doubleVal(bitsHex: string): PreservesValue {
  if (!LOWER_HEX_16.test(bitsHex)) {
    throw new PreservesError('double bits must be exactly 16 lowercase hexadecimal digits');
  }
  return { kind: 'double', bitsHex };
}

export function doubleFromNumber(value: number): PreservesValue {
  const buf = new ArrayBuffer(8);
  new DataView(buf).setFloat64(0, value, false);
  const hex = Buffer.from(buf).toString('hex');
  return doubleVal(hex);
}

export function doubleToNumber(bitsHex: string): number {
  if (!LOWER_HEX_16.test(bitsHex)) {
    throw new PreservesError('double bits must be exactly 16 lowercase hexadecimal digits');
  }
  const bytes = Buffer.from(bitsHex, 'hex');
  return new DataView(bytes.buffer, bytes.byteOffset, 8).getFloat64(0, false);
}

export function intVal(value: bigint | number): PreservesValue {
  if (typeof value === 'number') {
    if (!Number.isInteger(value)) {
      throw new PreservesError('int value must be an integer');
    }
    return { kind: 'int', value: BigInt(value) };
  }
  return { kind: 'int', value };
}

export function stringVal(value: string): PreservesValue {
  return { kind: 'string', value };
}

export function symbolVal(value: string): PreservesValue {
  return { kind: 'symbol', value };
}

export function bytesVal(value: Uint8Array): PreservesValue {
  return { kind: 'bytes', value: new Uint8Array(value) };
}

export function recordVal(label: PreservesValue, fields: readonly PreservesValue[]): PreservesValue {
  return { kind: 'record', label, fields: [...fields] };
}

export function namedRecord(label: string, fields: readonly PreservesValue[] = []): PreservesValue {
  return recordVal(symbolVal(label), fields);
}

export function sequenceVal(items: readonly PreservesValue[]): PreservesValue {
  return { kind: 'sequence', items: [...items] };
}

export function setVal(items: readonly PreservesValue[]): PreservesValue {
  return { kind: 'set', items: [...items] };
}

export function dictVal(
  entries: readonly (readonly [PreservesValue, PreservesValue])[],
): PreservesValue {
  return { kind: 'dictionary', entries: entries.map(([k, v]) => [k, v] as const) };
}

export function symbolDict(entries: Readonly<Record<string, PreservesValue>>): PreservesValue {
  const keys = Object.keys(entries).sort();
  return dictVal(keys.map((k) => [symbolVal(k), entries[k]!] as const));
}

export function embeddedVal(value: PreservesValue): PreservesValue {
  return { kind: 'embedded', value };
}

export function getSymbolField(value: PreservesValue, name: string): PreservesValue | undefined {
  if (value.kind !== 'dictionary') return undefined;
  for (const [k, v] of value.entries) {
    if (k.kind === 'symbol' && k.value === name) return v;
  }
  return undefined;
}

const MAX_JSON_DEPTH = 128;
const JSON_NUMBER_RE = /-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?/y;

// Strict JSON parser rejecting duplicate object keys at every depth.
export function parseJsonUnique(text: string): unknown {
  let pos = 0;
  const len = text.length;

  const skipWs = (): void => {
    while (pos < len) {
      const code = text.charCodeAt(pos);
      if (code === 0x20 || code === 0x09 || code === 0x0a || code === 0x0d) pos++;
      else break;
    }
  };

  const parseString = (): string => {
    const start = pos;
    if (text[pos] !== '"') throw new PreservesError(`expected '"' at ${pos}`);
    pos++;
    while (pos < len) {
      const ch = text[pos];
      if (ch === '\\') {
        pos += 2;
        continue;
      }
      if (ch === '"') {
        pos++;
        try {
          return JSON.parse(text.slice(start, pos)) as string;
        } catch (err) {
          throw new PreservesError(`invalid JSON string: ${String(err)}`);
        }
      }
      if (text.charCodeAt(pos) < 0x20) {
        throw new PreservesError(`unescaped control character at ${pos}`);
      }
      pos++;
    }
    throw new PreservesError('unterminated JSON string');
  };

  const parseValue = (depth: number): unknown => {
    if (depth > MAX_JSON_DEPTH) {
      throw new PreservesError(`JSON nesting exceeds maximum depth ${MAX_JSON_DEPTH}`);
    }
    skipWs();
    if (pos >= len) throw new PreservesError('unexpected end of JSON');
    const ch = text[pos];
    if (ch === '{') return parseObject(depth + 1);
    if (ch === '[') return parseArray(depth + 1);
    if (ch === '"') return parseString();
    if (ch === 't' && text.startsWith('true', pos)) {
      pos += 4;
      return true;
    }
    if (ch === 'f' && text.startsWith('false', pos)) {
      pos += 5;
      return false;
    }
    if (ch === 'n' && text.startsWith('null', pos)) {
      pos += 4;
      return null;
    }
    JSON_NUMBER_RE.lastIndex = pos;
    const numMatch = JSON_NUMBER_RE.exec(text);
    if (numMatch) {
      pos += numMatch[0].length;
      const num = Number(numMatch[0]);
      if (!Number.isFinite(num)) throw new PreservesError('non-finite JSON number');
      return num;
    }
    throw new PreservesError(`unexpected token at ${pos}`);
  };

  const parseArray = (depth: number): unknown[] => {
    pos++; // '['
    const items: unknown[] = [];
    skipWs();
    if (text[pos] === ']') {
      pos++;
      return items;
    }
    while (true) {
      items.push(parseValue(depth));
      skipWs();
      if (text[pos] === ',') {
        pos++;
        continue;
      }
      if (text[pos] === ']') {
        pos++;
        return items;
      }
      throw new PreservesError(`expected ',' or ']' at ${pos}`);
    }
  };

  const parseObject = (depth: number): Record<string, unknown> => {
    pos++; // '{'
    const obj: Record<string, unknown> = Object.create(null) as Record<string, unknown>;
    const seen = new Set<string>();
    skipWs();
    if (text[pos] === '}') {
      pos++;
      return { ...obj };
    }
    while (true) {
      skipWs();
      const key = parseString();
      if (seen.has(key)) {
        throw new PreservesError(`duplicate JSON object member ${JSON.stringify(key)}`);
      }
      seen.add(key);
      skipWs();
      if (text[pos] !== ':') throw new PreservesError(`expected ':' at ${pos}`);
      pos++;
      obj[key] = parseValue(depth);
      skipWs();
      if (text[pos] === ',') {
        pos++;
        continue;
      }
      if (text[pos] === '}') {
        pos++;
        return { ...obj };
      }
      throw new PreservesError(`expected ',' or '}' at ${pos}`);
    }
  };

  const result = parseValue(0);
  skipWs();
  if (pos !== len) throw new PreservesError(`trailing characters at ${pos}`);
  return result;
}

export function encodeValue(value: PreservesValue): Record<string, unknown> {
  switch (value.kind) {
    case 'bool':
      return { t: 'bool', v: value.value };
    case 'double':
      return { t: 'double', bits: value.bitsHex };
    case 'int':
      return { t: 'int', v: value.value.toString(10) };
    case 'string':
      return { t: 'string', v: value.value };
    case 'symbol':
      return { t: 'symbol', v: value.value };
    case 'bytes':
      return { t: 'bytes', v: Buffer.from(value.value).toString('base64') };
    case 'record':
      return {
        t: 'record',
        label: encodeValue(value.label),
        fields: value.fields.map(encodeValue),
      };
    case 'sequence':
      return { t: 'sequence', items: value.items.map(encodeValue) };
    case 'set':
      return { t: 'set', items: value.items.map(encodeValue) };
    case 'dictionary':
      return {
        t: 'dictionary',
        entries: value.entries.map(([k, v]) => ({
          t: 'entry',
          key: encodeValue(k),
          value: encodeValue(v),
        })),
      };
    case 'embedded':
      return { t: 'embedded', value: encodeValue(value.value) };
  }
}

export function encodeDocument(value: PreservesValue): TaggedDocument {
  return {
    format: TRANSPORT_FORMAT,
    version: TRANSPORT_VERSION,
    value: encodeValue(value),
  };
}

export function encodeDocumentString(value: PreservesValue): string {
  return JSON.stringify(encodeDocument(value));
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function rejectExtra(obj: Record<string, unknown>, allowed: readonly string[], ctx: string): void {
  const allowedSet = new Set(allowed);
  for (const key of Object.keys(obj)) {
    if (!allowedSet.has(key)) {
      throw new PreservesError(`unexpected member ${JSON.stringify(key)} in ${ctx}`);
    }
  }
}

function canonicalKey(value: PreservesValue): string {
  return JSON.stringify(encodeValue(value));
}

export function decodeValue(raw: unknown, depth = 0): PreservesValue {
  if (!isPlainObject(raw)) {
    throw new PreservesError('tagged value must be a JSON object');
  }
  const tag = raw['t'];
  if (typeof tag !== 'string') {
    throw new PreservesError("tagged value must carry a string 't' tag");
  }

  switch (tag) {
    case 'bool': {
      rejectExtra(raw, ['t', 'v'], 'bool');
      if (typeof raw['v'] !== 'boolean') {
        throw new PreservesError('bool value must be a JSON boolean');
      }
      return boolVal(raw['v']);
    }
    case 'double': {
      rejectExtra(raw, ['t', 'bits'], 'double');
      const bits = raw['bits'];
      if (typeof bits !== 'string' || !LOWER_HEX_16.test(bits)) {
        throw new PreservesError('double bits must be exactly 16 lowercase hexadecimal digits');
      }
      return doubleVal(bits);
    }
    case 'int': {
      rejectExtra(raw, ['t', 'v'], 'int');
      const text = raw['v'];
      if (typeof text !== 'string' || !DECIMAL_INT.test(text)) {
        throw new PreservesError('int value must be canonical decimal integer text');
      }
      const digits = text.startsWith('-') ? text.length - 1 : text.length;
      if (digits > MAX_INTEGER_DIGITS) {
        throw new PreservesError(`integer exceeds ${MAX_INTEGER_DIGITS}-digit limit`);
      }
      return intVal(BigInt(text));
    }
    case 'string': {
      rejectExtra(raw, ['t', 'v'], 'string');
      if (typeof raw['v'] !== 'string') {
        throw new PreservesError('string value must be a JSON string');
      }
      return stringVal(raw['v']);
    }
    case 'symbol': {
      rejectExtra(raw, ['t', 'v'], 'symbol');
      if (typeof raw['v'] !== 'string') {
        throw new PreservesError('symbol value must be a JSON string');
      }
      return symbolVal(raw['v']);
    }
    case 'bytes': {
      rejectExtra(raw, ['t', 'v'], 'bytes');
      const text = raw['v'];
      if (typeof text !== 'string' || !/^[A-Za-z0-9+/]*={0,2}$/.test(text) || text.length % 4 !== 0) {
        throw new PreservesError('bytes value must be strict canonical Base64');
      }
      const decoded = Buffer.from(text, 'base64');
      if (decoded.toString('base64') !== text) {
        throw new PreservesError('bytes Base64 encoding is not canonical');
      }
      return bytesVal(decoded);
    }
    case 'record': {
      if (depth >= MAX_DEPTH) throw new PreservesError(`value nesting exceeds ${MAX_DEPTH} levels`);
      rejectExtra(raw, ['t', 'label', 'fields'], 'record');
      if (!('label' in raw)) throw new PreservesError('record is missing its label');
      const fields = raw['fields'];
      if (!Array.isArray(fields)) throw new PreservesError('record fields must be an array');
      return recordVal(
        decodeValue(raw['label'], depth + 1),
        fields.map((item) => decodeValue(item, depth + 1)),
      );
    }
    case 'sequence':
    case 'set': {
      if (depth >= MAX_DEPTH) throw new PreservesError(`value nesting exceeds ${MAX_DEPTH} levels`);
      rejectExtra(raw, ['t', 'items'], tag);
      const items = raw['items'];
      if (!Array.isArray(items)) throw new PreservesError(`${tag} items must be an array`);
      const decoded = items.map((item) => decodeValue(item, depth + 1));
      if (tag === 'set') {
        const seen = new Set<string>();
        for (const item of decoded) {
          const key = canonicalKey(item);
          if (seen.has(key)) throw new PreservesError('set contains a duplicate element');
          seen.add(key);
        }
        return setVal(decoded);
      }
      return sequenceVal(decoded);
    }
    case 'dictionary': {
      if (depth >= MAX_DEPTH) throw new PreservesError(`value nesting exceeds ${MAX_DEPTH} levels`);
      rejectExtra(raw, ['t', 'entries'], 'dictionary');
      const entriesRaw = raw['entries'];
      if (!Array.isArray(entriesRaw)) throw new PreservesError('dictionary entries must be an array');
      const entries: (readonly [PreservesValue, PreservesValue])[] = [];
      const seen = new Set<string>();
      for (const entry of entriesRaw) {
        if (!isPlainObject(entry)) throw new PreservesError('dictionary entry must be an object');
        rejectExtra(entry, ['t', 'key', 'value'], 'entry');
        if (entry['t'] !== 'entry') throw new PreservesError("dictionary entry must carry t='entry'");
        if (!('key' in entry) || !('value' in entry)) {
          throw new PreservesError('dictionary entry must carry key and value');
        }
        const k = decodeValue(entry['key'], depth + 1);
        const keySig = canonicalKey(k);
        if (seen.has(keySig)) throw new PreservesError('dictionary contains a duplicate key');
        seen.add(keySig);
        const v = decodeValue(entry['value'], depth + 1);
        entries.push([k, v] as const);
      }
      return dictVal(entries);
    }
    case 'embedded': {
      if (depth >= MAX_DEPTH) throw new PreservesError(`value nesting exceeds ${MAX_DEPTH} levels`);
      rejectExtra(raw, ['t', 'value'], 'embedded');
      if (!('value' in raw)) throw new PreservesError('embedded value is missing value');
      return embeddedVal(decodeValue(raw['value'], depth + 1));
    }
    default:
      throw new PreservesError(`unsupported tagged value type ${JSON.stringify(tag)}`);
  }
}

export function decodeDocumentValue(raw: unknown): PreservesValue {
  if (!isPlainObject(raw)) {
    throw new PreservesError('transport document must be a JSON object');
  }
  rejectExtra(raw, ['format', 'version', 'value'], 'document');
  if (raw['format'] !== TRANSPORT_FORMAT) {
    throw new PreservesError(`unsupported transport format ${JSON.stringify(raw['format'])}`);
  }
  if (raw['version'] !== TRANSPORT_VERSION) {
    throw new PreservesError(`unsupported transport version ${JSON.stringify(raw['version'])}`);
  }
  if (!('value' in raw)) {
    throw new PreservesError('transport document is missing its value');
  }
  return decodeValue(raw['value'], 0);
}

export function decodeDocument(text: string): PreservesValue {
  return decodeDocumentValue(parseJsonUnique(text));
}

// --- Typed Mneme Domain Value Builders ---

function requireHex32(hex: string, label: string): string {
  if (!LOWER_HEX_32.test(hex)) {
    throw new PreservesError(`${label} must be 32 lowercase hexadecimal digits`);
  }
  return hex;
}

export function recordIdValue(hex: string): PreservesValue {
  return namedRecord('record-id', [stringVal(requireHex32(hex, 'record-id'))]);
}

export function revisionIdValue(hex: string): PreservesValue {
  return namedRecord('revision-id', [stringVal(requireHex32(hex, 'revision-id'))]);
}

export function workspaceRevisionValue(hex: string): PreservesValue {
  return namedRecord('workspace-revision', [stringVal(requireHex32(hex, 'workspace-revision'))]);
}

export function scopeValue(scope: string): PreservesValue {
  const idx = scope.indexOf(':');
  if (idx < 0) throw new PreservesError('scope must be class:local');
  const cls = scope.slice(0, idx);
  const local = scope.slice(idx + 1);
  if (!SCOPE_CLASSES.has(cls) || local.trim().length === 0) {
    throw new PreservesError(`invalid scope ${JSON.stringify(scope)}`);
  }
  return namedRecord('scope', [symbolVal(cls), stringVal(local)]);
}

export function instantValue(nanos: bigint | number): PreservesValue {
  return namedRecord('instant', [intVal(nanos)]);
}

export function validTimeInstant(nanos: bigint | number): PreservesValue {
  const inst = instantValue(nanos);
  return namedRecord('valid-time', [inst, inst]);
}

export function recordedTimeValue(nanos: bigint | number, revisionOrder: bigint | number = 0): PreservesValue {
  return namedRecord('recorded-time', [instantValue(nanos), intVal(revisionOrder)]);
}

export function localRefValue(targetHex: string, kind: string): PreservesValue {
  return namedRecord('local-ref', [recordIdValue(targetHex), symbolVal(kind)]);
}

export function pinnedRefValue(targetHex: string, revisionHex: string, kind: string): PreservesValue {
  return namedRecord('pinned-ref', [
    recordIdValue(targetHex),
    revisionIdValue(revisionHex),
    symbolVal(kind),
  ]);
}

export interface RecordEnvelopeParams {
  readonly kind: string;
  readonly recordId: string;
  readonly revisionId: string;
  readonly scope: string;
  readonly recordedNanos: bigint | number;
  readonly payload: Readonly<Record<string, PreservesValue>>;
  readonly predecessor?: string;
  readonly schemaVersion?: number;
  readonly revisionOrder?: bigint | number;
}

export function recordEnvelope(params: RecordEnvelopeParams): PreservesValue {
  const pred = params.predecessor === undefined ? symbolVal('none') : revisionIdValue(params.predecessor);
  return namedRecord('mneme-record', [
    intVal(params.schemaVersion ?? 1),
    symbolVal(params.kind),
    recordIdValue(params.recordId),
    revisionIdValue(params.revisionId),
    pred,
    scopeValue(params.scope),
    recordedTimeValue(params.recordedNanos, params.revisionOrder ?? 0),
    symbolDict(params.payload),
  ]);
}

export interface EpisodeRecordParams {
  readonly recordId: string;
  readonly revisionId: string;
  readonly scope: string;
  readonly actor: string;
  readonly episodeType: string;
  readonly occurredNanos: bigint | number;
  readonly summary: string;
  readonly recordedNanos?: bigint | number;
  readonly sourceRef?: PreservesValue;
  readonly related?: readonly PreservesValue[];
}

export function episodeRecord(params: EpisodeRecordParams): PreservesValue {
  const payload: Record<string, PreservesValue> = {
    actor: stringVal(params.actor),
    'episode-type': symbolVal(params.episodeType),
    occurred: validTimeInstant(params.occurredNanos),
    summary: stringVal(params.summary),
  };
  if (params.sourceRef !== undefined) payload['source'] = params.sourceRef;
  if (params.related && params.related.length > 0) payload['related'] = setVal(params.related);
  return recordEnvelope({
    kind: 'episode',
    recordId: params.recordId,
    revisionId: params.revisionId,
    scope: params.scope,
    recordedNanos: params.recordedNanos ?? params.occurredNanos,
    payload,
  });
}

export interface CheckpointRecordParams {
  readonly recordId: string;
  readonly revisionId: string;
  readonly scope: string;
  readonly goal: string;
  readonly state: string;
  readonly recordedNanos: bigint | number;
  readonly workspaceRevision?: string;
  readonly episodes?: readonly PreservesValue[];
  readonly verifiedOutcomes?: readonly PreservesValue[];
  readonly note?: string;
}

export function checkpointRecord(params: CheckpointRecordParams): PreservesValue {
  const payload: Record<string, PreservesValue> = {
    goal: stringVal(params.goal),
    state: symbolVal(params.state),
    episodes: setVal(params.episodes ?? []),
    'verified-outcomes': setVal(params.verifiedOutcomes ?? []),
  };
  if (params.workspaceRevision !== undefined) {
    payload['revision'] = workspaceRevisionValue(params.workspaceRevision);
  }
  if (params.note !== undefined) payload['note'] = stringVal(params.note);
  return recordEnvelope({
    kind: 'checkpoint',
    recordId: params.recordId,
    revisionId: params.revisionId,
    scope: params.scope,
    recordedNanos: params.recordedNanos,
    payload,
    schemaVersion: params.workspaceRevision !== undefined ? 2 : 1,
  });
}
