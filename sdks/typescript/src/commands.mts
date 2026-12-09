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

export type LexicalVersion = 'bm25f-v3' | 'bm25-v2';
export type RelativeTemporalPolicy = 'soft-proximity' | 'hard-filter';

export interface TemporalConstraint {
  readonly validAt?: string;
  readonly validBetween?: readonly [string, string];
  readonly recordedBetween?: readonly [string, string];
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
  readonly lexicalVersion?: LexicalVersion;
  readonly languageHint?: string;
  readonly temporalConstraint?: TemporalConstraint;
  readonly relativeTemporalPolicy?: RelativeTemporalPolicy;
  readonly queryBudgetBytes?: number;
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
  if (params.lexicalVersion !== undefined) args['lexical_version'] = params.lexicalVersion;
  if (params.languageHint !== undefined) args['language_hint'] = params.languageHint;
  if (params.temporalConstraint !== undefined) {
    const constraint: Record<string, unknown> = {};
    if (params.temporalConstraint.validAt !== undefined) {
      constraint['valid_at'] = params.temporalConstraint.validAt;
    }
    if (params.temporalConstraint.validBetween !== undefined) {
      constraint['valid_between'] = [...params.temporalConstraint.validBetween];
    }
    if (params.temporalConstraint.recordedBetween !== undefined) {
      constraint['recorded_between'] = [...params.temporalConstraint.recordedBetween];
    }
    args['temporal_constraint'] = constraint;
  }
  if (params.relativeTemporalPolicy !== undefined) {
    args['relative_temporal_policy'] = params.relativeTemporalPolicy;
  }
  if (params.queryBudgetBytes !== undefined) {
    args['query_budget_bytes'] = params.queryBudgetBytes;
  }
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

export type BranchConflictResolution = 'keep-parent' | 'take-branch' | 'mark-disputed';

export interface McpBranchCreateParams {
  readonly requestId: string;
  readonly name: string;
  readonly scope?: string;
  readonly baseRevision?: string;
  readonly actor?: string;
  readonly purpose?: string;
}

export function mcpBranchCreateArguments(params: McpBranchCreateParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    name: params.name,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.baseRevision !== undefined) args['base_revision'] = params.baseRevision;
  if (params.actor !== undefined) args['actor'] = params.actor;
  if (params.purpose !== undefined) args['purpose'] = params.purpose;
  return args;
}

export interface McpBranchListParams {
  readonly requestId: string;
  readonly scope?: string;
  readonly includeClosed?: boolean;
  readonly limit?: number;
}

export function mcpBranchListArguments(params: McpBranchListParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.includeClosed !== undefined) args['include_closed'] = params.includeClosed;
  if (params.limit !== undefined) args['limit'] = params.limit;
  return args;
}

export interface McpBranchDiffParams {
  readonly requestId: string;
  readonly branch: string;
  readonly scope?: string;
  readonly maxEntries?: number;
}

export function mcpBranchDiffArguments(params: McpBranchDiffParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    branch: params.branch,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.maxEntries !== undefined) args['max_entries'] = params.maxEntries;
  return args;
}

export interface McpBranchMergeParams {
  readonly requestId: string;
  readonly branch: string;
  readonly scope?: string;
  readonly actor?: string;
  readonly idempotencyKey?: string;
  readonly resolutions?: Readonly<Record<string, BranchConflictResolution>>;
}

export function mcpBranchMergeArguments(params: McpBranchMergeParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    branch: params.branch,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.actor !== undefined) args['actor'] = params.actor;
  if (params.idempotencyKey !== undefined) args['idempotency_key'] = params.idempotencyKey;
  if (params.resolutions !== undefined) args['resolutions'] = { ...params.resolutions };
  return args;
}

export interface McpBranchAbortParams {
  readonly requestId: string;
  readonly branch: string;
  readonly scope?: string;
  readonly actor?: string;
  readonly reason?: string;
}

export function mcpBranchAbortArguments(params: McpBranchAbortParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    branch: params.branch,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.actor !== undefined) args['actor'] = params.actor;
  if (params.reason !== undefined) args['reason'] = params.reason;
  return args;
}

export type PlaybookStepInput =
  | string
  | {
      readonly instruction: string;
      readonly verification?: string;
    };

function serializePlaybookSteps(steps: readonly PlaybookStepInput[]): unknown[] {
  return steps.map((step) => {
    if (typeof step === 'string') return step;
    const obj: Record<string, string> = { instruction: step.instruction };
    if (step.verification !== undefined) obj['verification'] = step.verification;
    return obj;
  });
}

export interface McpPlaybookCreateParams {
  readonly requestId: string;
  readonly title: string;
  readonly steps: readonly PlaybookStepInput[];
  readonly scope?: string;
  readonly actor?: string;
  readonly triggerTags?: readonly string[];
  readonly preconditions?: readonly string[];
  readonly pinDependencies?: readonly string[];
  readonly outcomeEvidence?: readonly string[];
  readonly idempotencyKey?: string;
}

export function mcpPlaybookCreateArguments(params: McpPlaybookCreateParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    title: params.title,
    steps: serializePlaybookSteps(params.steps),
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.actor !== undefined) args['actor'] = params.actor;
  if (params.triggerTags !== undefined) args['trigger_tags'] = [...params.triggerTags];
  if (params.preconditions !== undefined) args['preconditions'] = [...params.preconditions];
  if (params.pinDependencies !== undefined) args['pin_dependencies'] = [...params.pinDependencies];
  if (params.outcomeEvidence !== undefined) args['outcome_evidence'] = [...params.outcomeEvidence];
  if (params.idempotencyKey !== undefined) args['idempotency_key'] = params.idempotencyKey;
  return args;
}

export interface McpPlaybookListParams {
  readonly requestId: string;
  readonly scope?: string;
  readonly includeInactive?: boolean;
  readonly limit?: number;
}

export function mcpPlaybookListArguments(params: McpPlaybookListParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.includeInactive !== undefined) args['include_inactive'] = params.includeInactive;
  if (params.limit !== undefined) args['limit'] = params.limit;
  return args;
}

export interface McpPlaybookInspectParams {
  readonly requestId: string;
  readonly playbookId: string;
  readonly scope?: string;
  readonly history?: boolean;
}

export function mcpPlaybookInspectArguments(params: McpPlaybookInspectParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    playbook_id: params.playbookId,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.history !== undefined) args['history'] = params.history;
  return args;
}

export interface McpPlaybookReverifyParams {
  readonly requestId: string;
  readonly playbookId: string;
  readonly scope?: string;
  readonly actor?: string;
  readonly pinDependencies?: readonly string[];
  readonly outcomeEvidence?: readonly string[];
  readonly title?: string;
  readonly triggerTags?: readonly string[];
  readonly preconditions?: readonly string[];
  readonly steps?: readonly PlaybookStepInput[];
  readonly idempotencyKey?: string;
}

export function mcpPlaybookReverifyArguments(params: McpPlaybookReverifyParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    playbook_id: params.playbookId,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.actor !== undefined) args['actor'] = params.actor;
  if (params.pinDependencies !== undefined) args['pin_dependencies'] = [...params.pinDependencies];
  if (params.outcomeEvidence !== undefined) args['outcome_evidence'] = [...params.outcomeEvidence];
  if (params.title !== undefined) args['title'] = params.title;
  if (params.triggerTags !== undefined) args['trigger_tags'] = [...params.triggerTags];
  if (params.preconditions !== undefined) args['preconditions'] = [...params.preconditions];
  if (params.steps !== undefined) args['steps'] = serializePlaybookSteps(params.steps);
  if (params.idempotencyKey !== undefined) args['idempotency_key'] = params.idempotencyKey;
  return args;
}

export type WatchKind = 'playbook-invalidation' | 'conflict' | 'entity-touch';

export interface McpWatchPollParams {
  readonly requestId: string;
  readonly kind: WatchKind;
  readonly scope?: string;
  readonly sinceRevision?: string;
  readonly entityId?: string;
  readonly maxRows?: number;
  readonly maxFuel?: number;
  readonly maxDeltaTuples?: number;
}

export function mcpWatchPollArguments(params: McpWatchPollParams): Record<string, unknown> {
  const args: Record<string, unknown> = {
    contract_version: MCP_CONTRACT_VERSION,
    request_id: params.requestId,
    kind: params.kind,
  };
  if (params.scope !== undefined) args['scope'] = params.scope;
  if (params.sinceRevision !== undefined) args['since_revision'] = params.sinceRevision;
  if (params.entityId !== undefined) args['entity_id'] = params.entityId;
  if (params.maxRows !== undefined) args['max_rows'] = params.maxRows;
  if (params.maxFuel !== undefined) args['max_fuel'] = params.maxFuel;
  if (params.maxDeltaTuples !== undefined) args['max_delta_tuples'] = params.maxDeltaTuples;
  return args;
}
