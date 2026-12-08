// Thin typed wrapper for `mneme.sync-capability.v1` attenuated tokens.

import { readFile } from 'node:fs/promises';
import { parseJsonUnique } from './preserves.mts';

export const CAPABILITY_SCHEMA = 'mneme.sync-capability.v1' as const;
export const MAX_CAPABILITY_BYTES = 64 * 1024;

export type CapabilityAuthority = 'read-only' | 'sync-pull' | 'sync-push';

export type CapabilityScope =
  | { readonly mode: 'wildcard' }
  | { readonly mode: 'scopes'; readonly scopes: readonly string[] };

export interface CapabilityLink {
  readonly tokenId: string;
  readonly parentId?: string;
  readonly vaultId: string;
  readonly issuer: string;
  readonly subject: string;
  readonly scope: CapabilityScope;
  readonly authority: CapabilityAuthority;
  readonly issuedAtSecs: number;
  readonly expiresAtSecs: number;
  readonly remainingDepth: number;
  readonly signature: string;
}

export interface CapabilityTokenDocument {
  readonly schema: typeof CAPABILITY_SCHEMA;
  readonly links: readonly CapabilityLink[];
}

export class CapabilityError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'CapabilityError';
  }
}

const REQUIRED_LINK_FIELDS: readonly (keyof CapabilityLink)[] = [
  'tokenId',
  'vaultId',
  'issuer',
  'subject',
  'scope',
  'authority',
  'issuedAtSecs',
  'expiresAtSecs',
  'remainingDepth',
  'signature',
];

export class CapabilityToken {
  readonly raw: CapabilityTokenDocument;

  constructor(raw: unknown) {
    if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
      throw new CapabilityError('capability token must be a JSON object');
    }
    const obj = raw as Record<string, unknown>;
    if (obj['schema'] !== CAPABILITY_SCHEMA) {
      throw new CapabilityError(`unsupported capability schema ${JSON.stringify(obj['schema'])}`);
    }
    const links = obj['links'];
    if (!Array.isArray(links) || links.length === 0) {
      throw new CapabilityError('capability token must carry at least one link');
    }
    for (const link of links) {
      if (typeof link !== 'object' || link === null || Array.isArray(link)) {
        throw new CapabilityError('capability link must be a JSON object');
      }
      const record = link as Record<string, unknown>;
      for (const field of REQUIRED_LINK_FIELDS) {
        if (!(field in record)) {
          throw new CapabilityError(`capability link missing ${field}`);
        }
      }
    }
    this.raw = raw as CapabilityTokenDocument;
  }

  static fromJson(text: string): CapabilityToken {
    if (Buffer.byteLength(text, 'utf8') > MAX_CAPABILITY_BYTES) {
      throw new CapabilityError('capability token exceeds MAX_CAPABILITY_BYTES');
    }
    return new CapabilityToken(parseJsonUnique(text));
  }

  static async fromFile(filePath: string): Promise<CapabilityToken> {
    const bytes = await readFile(filePath);
    if (bytes.length > MAX_CAPABILITY_BYTES) {
      throw new CapabilityError('capability token file exceeds MAX_CAPABILITY_BYTES');
    }
    return CapabilityToken.fromJson(bytes.toString('utf8'));
  }

  static fromBase64Url(encoded: string): CapabilityToken {
    const trimmed = encoded.trim();
    const bytes = Buffer.from(trimmed, 'base64url');
    if (bytes.length > MAX_CAPABILITY_BYTES) {
      throw new CapabilityError('decoded capability token exceeds MAX_CAPABILITY_BYTES');
    }
    return CapabilityToken.fromJson(bytes.toString('utf8'));
  }

  toJson(): string {
    const encoded = JSON.stringify(this.raw);
    if (Buffer.byteLength(encoded, 'utf8') > MAX_CAPABILITY_BYTES) {
      throw new CapabilityError('encoded capability token exceeds MAX_CAPABILITY_BYTES');
    }
    return encoded;
  }

  toBase64Url(): string {
    return Buffer.from(this.toJson(), 'utf8').toString('base64url');
  }

  get rootLink(): CapabilityLink {
    return this.raw.links[0]!;
  }

  get leafLink(): CapabilityLink {
    return this.raw.links[this.raw.links.length - 1]!;
  }

  get rootId(): string {
    return this.rootLink.tokenId;
  }

  get leafId(): string {
    return this.leafLink.tokenId;
  }

  get vaultId(): string {
    return this.leafLink.vaultId;
  }

  get subject(): string {
    return this.leafLink.subject;
  }

  get authority(): CapabilityAuthority {
    return this.leafLink.authority;
  }

  get scope(): CapabilityScope {
    return this.leafLink.scope;
  }

  get expiresAtSecs(): number {
    return this.leafLink.expiresAtSecs;
  }
}
