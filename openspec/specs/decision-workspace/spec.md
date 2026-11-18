# decision-workspace Specification

## Purpose
An engineering investigation is one inspectable record: the question, the
alternatives considered, retained attempts including failures, attributed
choices with their exact supporting and challenging sources, and what must be
reconsidered when an assumption or piece of evidence changes. Native Cairn
ADRs are shown as their owner reports them, never accepted here. Passages of
retained notes are cited by exact revision and byte range, and reopen at that
revision; a draft is never cited. The desktop, CLI and library share one
service and show the same revision, scope, status and support.

## Requirements

### Requirement: Investigations retain explicit alternatives and choices

The application SHALL provide bounded question/list/details and shared CLI/API
views with considered alternatives, decisive assumptions, exact supporting and
challenging claims/sources, current interpretation, unresolved questions and
related native work.

#### Scenario: One retained investigation
- **WHEN** an investigation records two options, multiple attempts including a failed implementation and an attributed choice
- **THEN** its shared UI/API projection retains the attempts, setup/source/artifact references or explicit unavailable artifacts, outcome distinctions and supporting/challenging evidence

### Requirement: Consequential choices are attributed and kept distinct

Consequential choices SHALL retain identity/revision, option, attributed maker,
rationale, effective scope, authority/policy and subsequent work. Local
research, proposed and native accepted decisions MUST remain distinct.
Summaries and preferences MUST NOT become empirical evidence.

#### Scenario: A change of mind
- **WHEN** a user replaces a choice or rejects an option
- **THEN** the earlier decision and rejected option/reason remain retained, the successor is explicit and editing the current interpretation does not rewrite historical choices

### Requirement: Typed relations preserve their meanings

Organizational placement, prerequisites, evidential support/challenge, provenance,
supersession and production-by-attempt SHALL remain distinguishable. Evidential
links SHALL name the engine evidence for the actual target claim and matching
relation. Prerequisite, provenance and supersession cycles SHALL refuse.

#### Scenario: A parent edge is not support
- **WHEN** an organizational edge borrows an evidence pin or a support edge names evidence for an unrelated claim
- **THEN** command validation refuses it without changing the canonical investigation

### Requirement: Impact reuses current evidence eligibility

Impact SHALL distinguish corrected/retracted decisive assumptions, changed
source references, surviving independent support, final-support withdrawal,
conflicting observation, pruning, inaccessibility and omitted coverage. It MUST
NOT mark every descendant false or count copied summaries as independent roots.

#### Scenario: One justification is withdrawn
- **WHEN** one of two independent supports is withdrawn
- **THEN** the eligible alternative and exact reason remain inspectable; withdrawing the last support and introducing a conflict yield distinct labelled results

#### Scenario: An explanation is bounded
- **WHEN** relevant support lies outside the requested bound
- **THEN** omissions and unresolved consequences remain explicit rather than implying complete absence

### Requirement: Native owners retain authority

Native OpenSpec/Cairn/Kiln obligations, attempts and candidate-bound observations
SHALL be inspected from exact owner-source revisions separately from planning
cues. Cairn ADR projections SHALL retain native document/state/content identities,
owner lifecycle/conflict/publication and exact receipts. Mneme MUST NOT provide a
competing ADR acceptance store or dispatch work as a side effect of navigation.

#### Scenario: An accepted native ADR is inspected
- **WHEN** the operator captures actual read-only Cairn status
- **THEN** the recorded owner revision/status is displayed faithfully and graph/structured edits cannot accept, alter or supersede that native ADR

### Requirement: Shared commands preserve stale intent and current access

UI and CLI/API SHALL agree on selected revision, scope, support and status. Every
edit SHALL carry expected revision, base, generation and stable operation key.
Stale refusal SHALL preserve proposed edits and require explicit reconciliation.
Current access/forgetting SHALL apply to historical and cached projections.

#### Scenario: A response is lost or a competing edit wins
- **WHEN** a caller retries the same intent or submits a genuinely stale intent
- **THEN** replay returns the original commit once, while the stale intent is refused without rewriting the winner or the user's proposal

### Requirement: Passages identify exact committed captured bytes

Selections SHALL bind document/source/revisions, source digest, half-open UTF-8
range, quote digest and retained representation. Rendered/source coordinates
SHALL use checked mappings, not path, screen position or quote-search guesses.
Draft content SHALL remain draft until committed through the ordinary boundary.

#### Scenario: Repeated Unicode, code and markup
- **WHEN** repeated or combining text, wrapped text, code or rendered-part source is selected
- **THEN** the exact supplied range is quoted if its map is byte-faithful and contiguous, otherwise an explicit unavailable/ambiguous result is returned

### Requirement: Attach copy and reopen share validated identity

Attach-to-research/work and Copy citation SHALL use the common command boundary,
keep quotation, interpretation and accepted claim distinct, and revalidate view,
revision, generation and scope. Reopen SHALL read/highlight the retained revision,
show its recorded URL/capture time and never redirect to newest text. Opening
the live URL SHALL remain a separate explicit external action.

#### Scenario: A captured article changes after attachment
- **WHEN** a synthetic article is selected and attached, the app restarts and the note is edited or renamed
- **THEN** reopening still returns the exact captured passage and original source metadata, not the newest note or a live-page preservation claim

#### Scenario: Two views or later forgetting
- **WHEN** two views select different occurrences, a generation becomes stale, or material is forgotten/inaccessible/pruned
- **THEN** selections remain view-specific; stale attachment refuses and unavailable retained bytes cannot be shown or exported through historical/cache paths

### Requirement: Research actions work without pointer or color

Keyboard, menu/palette and pointer actions SHALL share validation, visible focus
and textual status. Evidence navigation SHALL preserve a return path to the
originating investigation and selected revision. Bounds and omissions SHALL be
visible without color. No OS accessibility support is implied.

#### Scenario: Keyboard evidence return
- **WHEN** a keyboard user selects an investigation, opens exact evidence and returns
- **THEN** the same selected result/revision is retained and result focus/status are restored

### Requirement: Pilot reports are not fabricated runs

The retained manifest-reuse pilot SHALL bind supplied README/results and label
missing originals/setup explicitly. Importing the reported 18.3% regression
against a 10% limit MUST NOT claim a new benchmark execution.

#### Scenario: Only the retained README exists
- **WHEN** the operator imports the retained report without original result artifacts
- **THEN** the investigation quotes that report and records missing historical evidence without generating timings or claiming reproduced performance
