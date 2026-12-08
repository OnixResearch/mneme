// Thin typed builders for `mneme.agent-command` v1 and MCP tools.

import {
  boolVal,
  bytesVal,
  encodeDocument,
  intVal,
  recordIdValue,
  revisionIdValue,
  scopeValue,
  sequenceVal,
  stringVal,
  symbolDict,
  symbolVal,
  workspaceRevisionValue,
} from './preserves.mts';
import type { PreservesValue, TaggedDocument } from './preserves.mts';

export const COMMAND_FORMAT = 'mneme.agent-command' as const;
export const COMMAND_VERSION = 1 as const;
export const RESULT_FORMAT = 'mneme.agent-result' as const;
export const RESULT_VERSION = 1 as const;
export const MCP_CONTRACT_VERSION = 1 as const;

export function commandEnvelope(
  requestId: string,
  operation: string,
  payload: Readonly<Record<string, PreservesValue>>,
): TaggedDocument {
  return encodeDocument(
    symbolDict({
      format: stringVal(COMMAND_FORMAT),
      version: intVal(COMMAND_VERSION),
      'request-id': stringVal(requestId),
      operation: symbolVal(operation),
      payload: symbolDict(payload),
    }),
  );
}

export function capabilitiesCommand(requestId: string): TaggedDocument {
  return commandEnvelope(requestId, 'capabilities', {});
}

export interface RecallCommandParams {
  readonly requestId: string;
  readonly scope: string;
  readonly query: string;
  readonly at: string;
  readonly revision?: string;
  readonly temporal?: 'current' | 'historical' | 'inspection';
  readonly modes?: readonly ('lexical' | 'structured' | 'vector' | 'semantic')[];
  readonly allowStale?: boolean;
  readonly allowFallback?: boolean;
  readonly allowPartial?: boolean;
  readonly includeDisputed?: boolean;
  readonly includeHypothetical?: boolean;
  readonly maxItems?: number;
  readonly maxContextBytes?: number;
  readonly maxQuoteBytes?: number;
  readonly maxTimeMs?: number;
}

export function recallCommand(params: RecallCommandParams): TaggedDocument {
  const payload: Record<string, PreservesValue> = {
    scope: scopeValue(params.scope),
    query: stringVal(params.query),
    at: stringVal(params.at),
  };
  if (params.revision !== undefined) payload['revision'] = workspaceRevisionValue(params.revision);
  if (params.temporal !== undefined) payload['temporal'] = symbolVal(params.temporal);
  if (params.modes !== undefined) payload['modes'] = sequenceVal(params.modes.map(symbolVal));
  if (params.allowStale !== undefined) payload['allow-stale'] = boolVal(params.allowStale);
  if (params.allowFallback !== undefined) payload['allow-fallback'] = boolVal(params.allowFallback);
  if (params.allowPartial !== undefined) payload['allow-partial'] = boolVal(params.allowPartial);
  if (params.includeDisputed !== undefined) payload['include-disputed'] = boolVal(params.includeDisputed);
  if (params.includeHypothetical !== undefined) payload['include-hypothetical'] = boolVal(params.includeHypothetical);
  if (params.maxItems !== undefined) payload['max-items'] = intVal(params.maxItems);
  if (params.maxContextBytes !== undefined) payload['max-context-bytes'] = intVal(params.maxContextBytes);
  if (params.maxQuoteBytes !== undefined) payload['max-quote-bytes'] = intVal(params.maxQuoteBytes);
  if (params.maxTimeMs !== undefined) payload['max-time-ms'] = intVal(params.maxTimeMs);
  return commandEnvelope(params.requestId, 'recall', payload);
}

export interface SourceBlobInput {
  readonly bytes: Uint8Array;
  readonly mediaType: string;
}

export interface RecordCommandParams {
  readonly requestId: string;
  readonly scope: string;
  readonly baseRevision: string;
  readonly idempotencyKey: string;
  readonly records: readonly PreservesValue[];
  readonly sources?: readonly SourceBlobInput[];
}

export function recordCommand(params: RecordCommandParams): TaggedDocument {
  const payload: Record<string, PreservesValue> = {
    scope: scopeValue(params.scope),
    'base-revision': workspaceRevisionValue(params.baseRevision),
    'idempotency-key': stringVal(params.idempotencyKey),
    records: sequenceVal(params.records),
  };
  if (params.sources !== undefined) {
    payload['sources'] = sequenceVal(
      params.sources.map((src) =>
        symbolDict({
          bytes: bytesVal(src.bytes),
          'media-type': stringVal(src.mediaType),
        }),
      ),
    );
  }
  return commandEnvelope(params.requestId, 'record', payload);
}

export interface ExplainCommandParams {
  readonly requestId: string;
  readonly scope: string;
  readonly assertion: string;
  readonly maxNodes?: number;
  readonly maxExcerptBytes?: number;
}

export function explainCommand(params: ExplainCommandParams): TaggedDocument {
  const payload: Record<string, PreservesValue> = {
    scope: scopeValue(params.scope),
    assertion: recordIdValue(params.assertion),
  };
  if (params.maxNodes !== undefined) payload['max-nodes'] = intVal(params.maxNodes);
  if (params.maxExcerptBytes !== undefined) payload['max-excerpt-bytes'] = intVal(params.maxExcerptBytes);
  return commandEnvelope(params.requestId, 'explain', payload);
}

export interface ReviseCommandParams {
  readonly requestId: string;
  readonly scope: string;
  readonly baseRevision: string;
  readonly idempotencyKey: string;
  readonly assertion: string;
  readonly action: 'supersede' | 'dispute' | 'retract';
  readonly rationale: string;
  readonly decision: string;
  readonly decisionRevision: string;
  readonly revisedRevision: string;
  readonly supersededBy?: string;
}

export function reviseCommand(params: ReviseCommandParams): TaggedDocument {
  const payload: Record<string, PreservesValue> = {
    scope: scopeValue(params.scope),
    'base-revision': workspaceRevisionValue(params.baseRevision),
    'idempotency-key': stringVal(params.idempotencyKey),
    assertion: recordIdValue(params.assertion),
    action: symbolVal(params.action),
    rationale: stringVal(params.rationale),
    decision: recordIdValue(params.decision),
    'decision-revision': revisionIdValue(params.decisionRevision),
    'revised-revision': revisionIdValue(params.revisedRevision),
  };
  if (params.supersededBy !== undefined) {
    payload['superseded-by'] = recordIdValue(params.supersededBy);
  }
  return commandEnvelope(params.requestId, 'revise', payload);
}

export interface ResumeCommandParams {
  readonly requestId: string;
  readonly scope: string;
  readonly checkpoint: string;
}

export function resumeCommand(params: ResumeCommandParams): TaggedDocument {
  return commandEnvelope(params.requestId, 'resume', {
    scope: scopeValue(params.scope),
    checkpoint: recordIdValue(params.checkpoint),
  });
}

export interface ForgetCommandParams {
  readonly requestId: string;
  readonly scope: string;
  readonly baseRevision: string;
  readonly idempotencyKey: string;
  readonly selectorKind: 'source' | 'source-revision' | 'assertion' | 'source-support';
  readonly target: string;
  readonly revision?: string;
  readonly effective?: string;
}

export function forgetCommand(params: ForgetCommandParams): TaggedDocument {
  const selector: Record<string, PreservesValue> = {
    kind: symbolVal(params.selectorKind),
    target: recordIdValue(params.target),
  };
  if (params.revision !== undefined) selector['revision'] = revisionIdValue(params.revision);
  const payload: Record<string, PreservesValue> = {
    scope: scopeValue(params.scope),
    'base-revision': workspaceRevisionValue(params.baseRevision),
    'idempotency-key': stringVal(params.idempotencyKey),
    selector: symbolDict(selector),
  };
  if (params.effective !== undefined) payload['effective'] = stringVal(params.effective);
  return commandEnvelope(params.requestId, 'forget', payload);
}

export interface McpRecallParams {
  readonly requestId: string;
  readonly query: string;
  readonly at: string;
  readonly scope?: string;
  readonly revision?: string;
  readonly temporal?: 'current' | 'historical' | 'inspection';
  readonly modes?: readonly string[];
  readonly maxItems?: number;
  readonly maxContextBytes?: number;
  readonly maxQuoteBytes?: number;
  readonly maxTimeMs?: number;
}

export function mcpRecallArguments(params: McpRecallParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    query: params.query,
    at: params.at,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.revision !== undefined) args['revision'] = params.revision;
  if (params.temporal !== undefined) args['temporal'] = params.temporal;
  if (params.modes !== undefined) args['modes'] = [...params.modes];
  if (params.maxItems !== undefined) args['max_items'] = params.maxItems;
  if (params.maxContextBytes !== undefined) args['max_context_bytes'] = params.maxContextBytes;
  if (params.maxQuoteBytes !== undefined) args['max_quote_bytes'] = params.maxQuoteBytes;
  if (params.maxTimeMs !== undefined) args['max_time_ms'] = params.maxTimeMs;
  return args;
}

export interface McpCompileContextParams {
  readonly requestId: string;
  readonly task: string;
  readonly scope?: string;
  readonly asOf?: string;
  readonly tokenBudget?: number;
  readonly maxBytes?: number;
}

export function mcpCompileContextArguments(params: McpCompileContextParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    task: params.task,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.asOf !== undefined) args['as_of'] = params.asOf;
  if (params.tokenBudget !== undefined) args['token_budget'] = params.tokenBudget;
  if (params.maxBytes !== undefined) args['max_bytes'] = params.maxBytes;
  return args;
}
