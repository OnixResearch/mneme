# Design: bounded branching memory scenarios

## Fixture and runner boundary

`mneme_eval::branching::run_file(fixtures_root, fixture_path)` loads the
existing `mneme.fixture-file` envelope for `evaluation/branching`, validates
the complete scenario before executing any branch, and returns a serializable
`mneme.branching-report`. The regular suite executor uses the same runner.
Fixture bytes, branch count, steps, repository files, elapsed time, process
output, and local verifier deadlines have explicit hard limits.

The versioned scenario contains a seed, fixed logical clock, scope, comparison
mode, initial repository and visible requirement, worker-visible observations,
a rooted branch tree, and a separately authored oracle. Unknown fields,
invalid IDs, duplicate branches, dangling or forward parent references,
nonmonotonic observations, missing required branches, and excessive bounds are
refused before execution. Worker input excludes oracle labels and expected
postconditions.

## Isolated branch execution

Each branch receives a fresh workspace and local repository, then replays its
declared ancestor chain before executing its own steps. Run and generated-record
identities are fresh per attempt. Branch-local failure, panic, cancellation, and
timeout are recorded as distinct terminal outcomes. A later sibling starts
from the original world and empty action history, never from a failed sibling's
mutations.

Fixed-transcript cases replay authored observations and compare deterministic
contract outcomes. The coding case is a closed-loop trajectory: a local Rust
repository is compiled and run by a bounded verifier, the initial candidate
fails the required stdout check, a repair passes, and a read-only Mneme resume
must preserve repository state, memory revision, and action counts. A changed
candidate or requirement invalidates prior verifier evidence and is checked
again against the actual current bytes.

## Memory and retention evidence

Memory cases create and revise real source, evidence, assertion, decision,
episode, and checkpoint records. Corrections preserve prior assertion
revisions; support roots are recomputed after a production source-support
retraction; source pruning and forgetting use `mneme-retention`; old-revision
recall uses `mneme-api` after a workspace restart. A separate scope-denied API
read must not disclose the source value. Reports record the actual returned
values, source status, root count, workspace revision, and payload existence.

## Draft custody evidence

The draft case uses `WorkspaceController` and `DraftStore` to create two real
editing sessions for one document, discovers their session/version candidates,
and compares that inventory against recursive filesystem enumeration. Explicit
recovery binds to the selected candidate's exact bytes, session, and version.
The independent walk also accounts for each session's empty `.owner.lock` leaf,
which the draft reader treats as metadata rather than a recoverable candidate.
During the real retention execution, a bounded fault hook creates an otherwise
valid temporary draft artifact after planning. The production receipt is not
accepted by itself: a fresh draft inventory and independent filesystem walk
must detect the unplanned artifact and incomplete cleanup. The exact artifact
is then removed through `DraftStore`, retention cleanup is resumed, and a final
filesystem walk must find no remaining draft files.

## Report interpretation

The report class is `contract-fixture`; observed success means these declared
production contracts held for this run. It is not a model-performance result,
an external benchmark, or evidence that an agent learned a better policy.
Existing continuation fixtures and their independent postcondition checks
remain unchanged.
