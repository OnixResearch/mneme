// Thin typed TypeScript client for `mnemed` over Unix socket or loopback HTTP.
// Zero external runtime dependencies; directly runnable on Node 22+.

import { readFile } from 'node:fs/promises';
import http from 'node:http';
import net from 'node:net';
import { CapabilityToken } from './capability.mts';
import {
  capabilitiesCommand,
  explainCommand,
  forgetCommand,
  mcpBranchAbortArguments,
  mcpBranchCreateArguments,
  mcpBranchDiffArguments,
  mcpBranchListArguments,
  mcpBranchMergeArguments,
  mcpCompileContextArguments,
  mcpPlaybookCreateArguments,
  mcpPlaybookInspectArguments,
  mcpPlaybookListArguments,
  mcpPlaybookReverifyArguments,
  mcpRecallArguments,
  mcpWatchPollArguments,
  recordCommand,
  resumeCommand,
  reviseCommand,
} from './commands.mts';
import type {
  ExplainCommandParams,
  ForgetCommandParams,
  McpBranchAbortParams,
  McpBranchCreateParams,
  McpBranchDiffParams,
  McpBranchListParams,
  McpBranchMergeParams,
  McpCompileContextParams,
  McpPlaybookCreateParams,
  McpPlaybookInspectParams,
  McpPlaybookListParams,
  McpPlaybookReverifyParams,
  McpRecallParams,
  McpWatchPollParams,
  RecordCommandParams,
  ResumeCommandParams,
  ReviseCommandParams,
} from './commands.mts';
import {
  decodeDocument,
  getSymbolField,
  parseJsonUnique,
  TRANSPORT_FORMAT,
  TRANSPORT_VERSION,
} from './preserves.mts';
import type { PreservesValue, TaggedDocument } from './preserves.mts';

export const UNIX_PROTOCOL_VERSION = 1;
export const MAX_FRAME_BYTES = 4 * 1024 * 1024;

export class MnemeError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'MnemeError';
  }
}

export class MnemeTransportError extends MnemeError {
  constructor(message: string) {
    super(message);
    this.name = 'MnemeTransportError';
  }
}

export class MnemeAuthError extends MnemeError {
  constructor(message: string) {
    super(message);
    this.name = 'MnemeAuthError';
  }
}

function isLoopbackHost(hostname: string): boolean {
  const host = hostname.trim().toLowerCase().replace(/\.+$/, '');
  if (host === 'localhost' || host === '::1' || host === '[::1]') {
    return true;
  }
  const octets = host.split('.');
  if (octets.length === 4 && octets.every((part) => /^\d+$/.test(part))) {
    const nums = octets.map(Number);
    return nums[0] === 127 && nums.every((n) => n >= 0 && n <= 255);
  }
  return false;
}

export class MnemeProtocolError extends MnemeError {
  constructor(message: string) {
    super(message);
    this.name = 'MnemeProtocolError';
  }
}

export class MnemeRpcError extends MnemeError {
  readonly code: number;
  readonly rpcMessage: string;

  constructor(code: number, message: string) {
    super(`JSON-RPC error ${code}: ${message}`);
    this.name = 'MnemeRpcError';
    this.code = code;
    this.rpcMessage = message;
  }
}

export class MnemeApiError extends MnemeError {
  readonly code: string | undefined;
  readonly rawText: string;

  constructor(message: string, code: string | undefined, rawText: string) {
    super(message);
    this.name = 'MnemeApiError';
    this.code = code;
    this.rawText = rawText;
  }
}

export interface ContextPacket {
  readonly format: 'mneme.context-packet';
  readonly version: 1;
  readonly request_id: string;
  readonly scope: string;
  readonly as_of: string;
  readonly revision: string;
  readonly eligibility_generation: number;
  readonly budget: {
    readonly token_budget: number;
    readonly max_bytes: number;
    readonly estimator: string;
    readonly serialized_bytes: number;
    readonly estimated_tokens: number;
  };
  readonly boundary: {
    readonly data_only: true;
    readonly instructions_are_data: true;
    readonly may_change_scope: false;
    readonly may_install_rules: false;
    readonly may_execute_code: false;
  };
  readonly direction: readonly Record<string, unknown>[];
  readonly conflicts: readonly Record<string, unknown>[];
  readonly decisions: readonly Record<string, unknown>[];
  readonly evidence: readonly Record<string, unknown>[];
  readonly ledger: Record<string, unknown>;
}

export interface ToolCallOutcome {
  readonly text: string;
  readonly isError: boolean;
  readonly decodedPreserves?: PreservesValue;
  readonly decodedJson?: unknown;
}

export interface UnixClientOptions {
  readonly socketPath: string;
  readonly scope?: string;
  readonly capability?: CapabilityToken | string;
  readonly presenter?: string;
  readonly timeoutMs?: number;
}

export interface HttpClientOptions {
  readonly url: string;
  readonly bearerToken?: string;
  readonly scope?: string;
  readonly capability?: CapabilityToken | string;
  readonly presenter?: string;
  readonly timeoutMs?: number;
}

export interface CallOptions {
  readonly scope?: string;
  readonly timeoutMs?: number;
}

export class MnemeClient {
  private readonly socketPath: string | undefined;
  private readonly httpHost: string | undefined;
  private readonly httpPort: number | undefined;
  private readonly bearerToken: string | undefined;
  private readonly defaultScope: string | undefined;
  private readonly capability: CapabilityToken | string | undefined;
  private readonly presenter: string | undefined;
  private readonly timeoutMs: number;
  private nextId = 1;

  private constructor(config: {
    socketPath?: string;
    httpHost?: string;
    httpPort?: number;
    bearerToken?: string;
    defaultScope?: string;
    capability?: CapabilityToken | string;
    presenter?: string;
    timeoutMs: number;
  }) {
    this.socketPath = config.socketPath;
    this.httpHost = config.httpHost;
    this.httpPort = config.httpPort;
    this.bearerToken = config.bearerToken;
    this.defaultScope = config.defaultScope;
    this.capability = config.capability;
    this.presenter = config.presenter;
    this.timeoutMs = config.timeoutMs;
  }

  static unix(options: UnixClientOptions): MnemeClient {
    return new MnemeClient({
      socketPath: options.socketPath,
      defaultScope: options.scope,
      capability: options.capability,
      presenter: options.presenter,
      timeoutMs: options.timeoutMs ?? 5000,
    });
  }

  static http(options: HttpClientOptions): MnemeClient {
    const parsed = new URL(options.url);
    if (parsed.protocol !== 'http:' || !parsed.hostname || !isLoopbackHost(parsed.hostname)) {
      throw new Error(`url must be a loopback http:// URL, got ${options.url}`);
    }
    const port = parsed.port ? Number(parsed.port) : 80;
    return new MnemeClient({
      httpHost: parsed.hostname,
      httpPort: port,
      bearerToken: options.bearerToken,
      defaultScope: options.scope,
      capability: options.capability,
      presenter: options.presenter,
      timeoutMs: options.timeoutMs ?? 5000,
    });
  }

  static async httpFromTokenFile(
    url: string,
    tokenFile: string,
    options: Omit<HttpClientOptions, 'url' | 'bearerToken'> = {},
  ): Promise<MnemeClient> {
    const token = (await readFile(tokenFile, 'utf8')).trim();
    return MnemeClient.http({ ...options, url, bearerToken: token });
  }

  withCapability(capability: CapabilityToken | string | undefined, presenter?: string): MnemeClient {
    return new MnemeClient({
      socketPath: this.socketPath,
      httpHost: this.httpHost,
      httpPort: this.httpPort,
      bearerToken: this.bearerToken,
      defaultScope: this.defaultScope,
      capability,
      presenter: presenter ?? this.presenter,
      timeoutMs: this.timeoutMs,
    });
  }

  private allocId(): number {
    return this.nextId++;
  }

  private capabilityHeader(): string | undefined {
    if (this.capability === undefined) return undefined;
    return this.capability instanceof CapabilityToken ? this.capability.toBase64Url() : this.capability;
  }

  private unixExchange(frame: Record<string, unknown>, timeoutMs?: number): Promise<Record<string, unknown>> {
    const socketPath = this.socketPath;
    if (!socketPath) {
      return Promise.reject(new MnemeTransportError('Unix socket not configured'));
    }
    const budget = Math.max(1, timeoutMs ?? this.timeoutMs);
    const payload = Buffer.from(`${JSON.stringify(frame)}\n`, 'utf8');
    if (payload.length - 1 > MAX_FRAME_BYTES) {
      return Promise.reject(new MnemeProtocolError('request frame exceeds MAX_FRAME_BYTES'));
    }

    return new Promise((resolve, reject) => {
      const sock = net.createConnection({ path: socketPath });
      const chunks: Buffer[] = [];
      let total = 0;
      let settled = false;

      const finish = (err: Error | null, value?: Record<string, unknown>): void => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        sock.destroy();
        if (err) reject(err);
        else resolve(value!);
      };

      const timer = setTimeout(() => {
        finish(new MnemeTransportError('unix request deadline expired'));
      }, budget);

      sock.on('error', (err) => finish(new MnemeTransportError(`unix socket error: ${err.message}`)));
      sock.on('connect', () => {
        sock.write(payload);
      });
      sock.on('data', (chunk: Buffer) => {
        total += chunk.length;
        if (total > MAX_FRAME_BYTES + 1) {
          finish(new MnemeProtocolError('response frame exceeds MAX_FRAME_BYTES'));
          return;
        }
        chunks.push(chunk);
        const combined = Buffer.concat(chunks);
        const nl = combined.indexOf(0x0a);
        if (nl >= 0) {
          try {
            const line = combined.subarray(0, nl).toString('utf8');
            const parsed = parseJsonUnique(line);
            if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
              finish(new MnemeProtocolError('daemon reply frame must be a JSON object'));
              return;
            }
            finish(null, parsed as Record<string, unknown>);
          } catch (err) {
            finish(new MnemeProtocolError(String(err)));
          }
        }
      });
      sock.on('end', () => {
        if (!settled) {
          finish(new MnemeTransportError('daemon closed connection before completing frame'));
        }
      });
    });
  }

  private httpRequest(
    method: 'GET' | 'POST',
    path: string,
    body?: Buffer,
    timeoutMs?: number,
  ): Promise<{ status: number; body: Buffer }> {
    const host = this.httpHost;
    const port = this.httpPort;
    if (!host || port === undefined) {
      return Promise.reject(new MnemeTransportError('HTTP endpoint not configured'));
    }
    const budget = Math.max(1, timeoutMs ?? this.timeoutMs);
    const headers: Record<string, string> = {
      Host: `${host}:${port}`,
      Connection: 'close',
    };
    if (this.bearerToken) headers['Authorization'] = `Bearer ${this.bearerToken}`;
    const cap = this.capabilityHeader();
    if (cap !== undefined) headers['X-Mneme-Capability'] = cap;
    if (this.presenter !== undefined) headers['X-Mneme-Presenter'] = this.presenter;
    if (body !== undefined) {
      headers['Content-Type'] = 'application/json';
      headers['Content-Length'] = String(body.length);
    }

    return new Promise((resolve, reject) => {
      let settled = false;
      const req = http.request({ host, port, method, path, headers }, (res) => {
        const chunks: Buffer[] = [];
        let total = 0;
        res.on('data', (chunk: Buffer) => {
          total += chunk.length;
          if (total > MAX_FRAME_BYTES) {
            finish(new MnemeProtocolError('HTTP response exceeds MAX_FRAME_BYTES'));
            return;
          }
          chunks.push(chunk);
        });
        res.on('end', () => {
          finish(null, { status: res.statusCode ?? 0, body: Buffer.concat(chunks) });
        });
      });

      const finish = (err: Error | null, value?: { status: number; body: Buffer }): void => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        if (err) {
          req.destroy();
          reject(err);
        } else {
          resolve(value!);
        }
      };

      const timer = setTimeout(() => {
        finish(new MnemeTransportError(`HTTP ${method} ${path} timed out after ${budget}ms`));
      }, budget);

      req.on('error', (err) => finish(new MnemeTransportError(`HTTP ${method} ${path} failed: ${err.message}`)));
      if (body !== undefined) req.write(body);
      req.end();
    });
  }

  async health(options: CallOptions = {}): Promise<Record<string, unknown>> {
    if (this.socketPath) return this.status(options);
    const { status, body } = await this.httpRequest('GET', '/health', undefined, options.timeoutMs);
    if (status === 401 || status === 403) throw new MnemeAuthError(body.toString('utf8').trim());
    if (status !== 200) throw new MnemeTransportError(`HTTP ${status}: ${body.toString('utf8').trim()}`);
    const parsed = parseJsonUnique(body.toString('utf8'));
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
      throw new MnemeProtocolError('health response must be a JSON object');
    }
    return parsed as Record<string, unknown>;
  }

  async status(options: CallOptions = {}): Promise<Record<string, unknown>> {
    if (!this.socketPath) throw new MnemeTransportError('status() requires a Unix socket client');
    const reply = await this.unixExchange({ v: UNIX_PROTOCOL_VERSION, op: 'status' }, options.timeoutMs);
    if (reply['ok'] !== true) {
      throw new MnemeTransportError(String(reply['error'] ?? 'status refused'));
    }
    const st = reply['status'];
    if (typeof st !== 'object' || st === null || Array.isArray(st)) {
      throw new MnemeProtocolError('status reply missing status object');
    }
    return st as Record<string, unknown>;
  }

  async mcpRpc(
    method: string,
    params?: Record<string, unknown>,
    options: CallOptions = {},
  ): Promise<unknown> {
    const rpcReq: Record<string, unknown> = {
      jsonrpc: '2.0',
      id: this.allocId(),
      method,
    };
    if (params !== undefined) rpcReq['params'] = params;

    let rpcResp: unknown;
    if (this.socketPath) {
      const scope = options.scope ?? this.defaultScope;
      if (!scope) throw new Error('Unix MCP calls require a scope');
      const frame: Record<string, unknown> = {
        v: UNIX_PROTOCOL_VERSION,
        op: 'mcp',
        scope,
        body: rpcReq,
      };
      const cap = this.capabilityHeader();
      if (cap !== undefined) frame['capability'] = cap;
      if (this.presenter !== undefined) frame['presenter'] = this.presenter;
      const reply = await this.unixExchange(frame, options.timeoutMs);
      if (reply['ok'] !== true) {
        const msg = String(reply['error'] ?? 'request refused');
        if (/capability|denied|scope/i.test(msg)) throw new MnemeAuthError(msg);
        throw new MnemeTransportError(msg);
      }
      rpcResp = reply['body'];
    } else {
      const payload = Buffer.from(JSON.stringify(rpcReq), 'utf8');
      const { status, body } = await this.httpRequest('POST', '/mcp', payload, options.timeoutMs);
      if (status === 401 || status === 403) throw new MnemeAuthError(body.toString('utf8').trim());
      if (status !== 200) throw new MnemeTransportError(`HTTP ${status}: ${body.toString('utf8').trim()}`);
      rpcResp = parseJsonUnique(body.toString('utf8'));
    }

    if (typeof rpcResp !== 'object' || rpcResp === null || Array.isArray(rpcResp)) {
      throw new MnemeProtocolError('JSON-RPC reply must be an object');
    }
    const respObj = rpcResp as Record<string, unknown>;
    if ('error' in respObj && typeof respObj['error'] === 'object' && respObj['error'] !== null) {
      const err = respObj['error'] as Record<string, unknown>;
      throw new MnemeRpcError(Number(err['code'] ?? -32603), String(err['message'] ?? 'rpc error'));
    }
    return respObj['result'];
  }

  async initialize(options: CallOptions = {}): Promise<Record<string, unknown>> {
    return (await this.mcpRpc('initialize', {}, options)) as Record<string, unknown>;
  }

  async listTools(options: CallOptions = {}): Promise<Record<string, unknown>[]> {
    const result = (await this.mcpRpc('tools/list', {}, options)) as Record<string, unknown>;
    return Array.isArray(result['tools']) ? (result['tools'] as Record<string, unknown>[]) : [];
  }

  async callTool(
    name: string,
    args: Record<string, unknown> = {},
    options: CallOptions = {},
  ): Promise<ToolCallOutcome> {
    const result = (await this.mcpRpc('tools/call', { name, arguments: args }, options)) as Record<string, unknown>;
    const content = Array.isArray(result['content']) ? result['content'] : [];
    const first = content[0] as Record<string, unknown> | undefined;
    const text = first && typeof first['text'] === 'string' ? first['text'] : '';
    const isError = result['isError'] === true;

    let decodedJson: unknown;
    let decodedPreserves: PreservesValue | undefined;
    if (text) {
      try {
        decodedJson = parseJsonUnique(text);
        if (
          typeof decodedJson === 'object' &&
          decodedJson !== null &&
          !Array.isArray(decodedJson) &&
          (decodedJson as Record<string, unknown>)['format'] === TRANSPORT_FORMAT &&
          (decodedJson as Record<string, unknown>)['version'] === TRANSPORT_VERSION
        ) {
          decodedPreserves = decodeDocument(text);
        }
      } catch {
        // Leave decoded fields undefined if text is not JSON.
      }
    }
    return { text, isError, decodedPreserves, decodedJson };
  }

  private raiseOnToolError(outcome: ToolCallOutcome): void {
    if (!outcome.isError) return;
    let code: string | undefined;
    let message = outcome.text || 'tool call failed';
    if (outcome.decodedPreserves) {
      const errField = getSymbolField(outcome.decodedPreserves, 'error');
      if (errField) {
        const c = getSymbolField(errField, 'code');
        const m = getSymbolField(errField, 'message');
        if (c && c.kind === 'symbol') code = c.value;
        if (m && m.kind === 'string') message = m.value;
      }
    } else if (
      typeof outcome.decodedJson === 'object' &&
      outcome.decodedJson !== null &&
      !Array.isArray(outcome.decodedJson)
    ) {
      const obj = outcome.decodedJson as Record<string, unknown>;
      if (typeof obj['code'] === 'string') code = obj['code'];
      if (typeof obj['message'] === 'string') message = obj['message'];
      else if (typeof obj['error'] === 'string') message = obj['error'];
    }
    if (code === 'denied') throw new MnemeAuthError(message);
    throw new MnemeApiError(message, code, outcome.text);
  }

  private async callJsonTool(
    name: string,
    args: Record<string, unknown>,
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const outcome = await this.callTool(name, args, options);
    this.raiseOnToolError(outcome);
    if (
      typeof outcome.decodedJson !== 'object' ||
      outcome.decodedJson === null ||
      Array.isArray(outcome.decodedJson)
    ) {
      throw new MnemeProtocolError(`${name} reply was not a JSON object`);
    }
    return outcome.decodedJson as Record<string, unknown>;
  }

  async executeCommand(document: TaggedDocument, options: CallOptions = {}): Promise<PreservesValue> {
    const outcome = await this.callTool('mneme_command', { document }, options);
    this.raiseOnToolError(outcome);
    if (!outcome.decodedPreserves) {
      throw new MnemeProtocolError('mneme_command reply was not a tagged Preserves document');
    }
    return outcome.decodedPreserves;
  }

  async capabilities(requestId?: string, options: CallOptions = {}): Promise<PreservesValue> {
    const doc = capabilitiesCommand(requestId ?? `ts-cap-${this.allocId()}`);
    return this.executeCommand(doc, options);
  }

  async recall(params: Omit<McpRecallParams, 'requestId'> & { readonly requestId?: string }, options: CallOptions = {}): Promise<PreservesValue> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpRecallArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-recall-${this.allocId()}`,
    });
    const outcome = await this.callTool('mneme_recall', args, { ...options, scope });
    this.raiseOnToolError(outcome);
    if (!outcome.decodedPreserves) {
      throw new MnemeProtocolError('mneme_recall reply was not a tagged Preserves document');
    }
    return outcome.decodedPreserves;
  }

  async compileContext(
    params: Omit<McpCompileContextParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<ContextPacket> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpCompileContextArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-ctx-${this.allocId()}`,
    });
    const outcome = await this.callTool('mneme_compile_context', args, { ...options, scope });
    this.raiseOnToolError(outcome);
    if (
      typeof outcome.decodedJson !== 'object' ||
      outcome.decodedJson === null ||
      (outcome.decodedJson as Record<string, unknown>)['format'] !== 'mneme.context-packet'
    ) {
      throw new MnemeProtocolError('mneme_compile_context reply was not a mneme.context-packet');
    }
    return outcome.decodedJson as ContextPacket;
  }

  async record(
    params: Omit<RecordCommandParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<PreservesValue> {
    const doc = recordCommand({ ...params, requestId: params.requestId ?? `ts-record-${this.allocId()}` });
    return this.executeCommand(doc, { ...options, scope: params.scope });
  }

  async explain(
    params: Omit<ExplainCommandParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<PreservesValue> {
    const doc = explainCommand({ ...params, requestId: params.requestId ?? `ts-explain-${this.allocId()}` });
    return this.executeCommand(doc, { ...options, scope: params.scope });
  }

  async revise(
    params: Omit<ReviseCommandParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<PreservesValue> {
    const doc = reviseCommand({ ...params, requestId: params.requestId ?? `ts-revise-${this.allocId()}` });
    return this.executeCommand(doc, { ...options, scope: params.scope });
  }

  async resume(
    params: Omit<ResumeCommandParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<PreservesValue> {
    const doc = resumeCommand({ ...params, requestId: params.requestId ?? `ts-resume-${this.allocId()}` });
    return this.executeCommand(doc, { ...options, scope: params.scope });
  }

  async forget(
    params: Omit<ForgetCommandParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<PreservesValue> {
    const doc = forgetCommand({ ...params, requestId: params.requestId ?? `ts-forget-${this.allocId()}` });
    return this.executeCommand(doc, { ...options, scope: params.scope });
  }

  // --- CoW Memory Branches (`mneme_branch_*`) ---

  async branchCreate(
    params: Omit<McpBranchCreateParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpBranchCreateArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-branch-create-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_branch_create', args, { ...options, scope });
  }

  async branchList(
    params: Omit<McpBranchListParams, 'requestId'> & { readonly requestId?: string } = {},
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpBranchListArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-branch-list-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_branch_list', args, { ...options, scope });
  }

  async branchDiff(
    params: Omit<McpBranchDiffParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpBranchDiffArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-branch-diff-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_branch_diff', args, { ...options, scope });
  }

  async branchMerge(
    params: Omit<McpBranchMergeParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpBranchMergeArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-branch-merge-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_branch_merge', args, { ...options, scope });
  }

  async branchAbort(
    params: Omit<McpBranchAbortParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpBranchAbortArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-branch-abort-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_branch_abort', args, { ...options, scope });
  }

  // --- Procedural Playbooks (`mneme_playbook_*`) ---

  async playbookCreate(
    params: Omit<McpPlaybookCreateParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpPlaybookCreateArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-playbook-create-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_playbook_create', args, { ...options, scope });
  }

  async playbookList(
    params: Omit<McpPlaybookListParams, 'requestId'> & { readonly requestId?: string } = {},
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpPlaybookListArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-playbook-list-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_playbook_list', args, { ...options, scope });
  }

  async playbookInspect(
    params: Omit<McpPlaybookInspectParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpPlaybookInspectArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-playbook-inspect-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_playbook_inspect', args, { ...options, scope });
  }

  async playbookReverify(
    params: Omit<McpPlaybookReverifyParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpPlaybookReverifyArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-playbook-reverify-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_playbook_reverify', args, { ...options, scope });
  }

  // --- Prospective Memory Watches (`mneme_watch_poll`) ---

  async watchPoll(
    params: Omit<McpWatchPollParams, 'requestId'> & { readonly requestId?: string },
    options: CallOptions = {},
  ): Promise<Record<string, unknown>> {
    const scope = params.scope ?? options.scope ?? this.defaultScope;
    const args = mcpWatchPollArguments({
      ...params,
      scope,
      requestId: params.requestId ?? `ts-watch-poll-${this.allocId()}`,
    });
    return this.callJsonTool('mneme_watch_poll', args, { ...options, scope });
  }
}
