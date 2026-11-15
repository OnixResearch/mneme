# Tasks: add-record-exchange

## 1. Engine

- [x] 1.1 Export canonical, bounded, signed workspace bundles with own-record
  filtering, exact source blobs, note aliases and active forget barriers;
  verified by the memory exchange tests.
- [x] 1.2 Authenticate trusted bundles and import records idempotently through
  memory validation while retaining foreign decisions as records; verified by
  the memory exchange tests.
- [x] 1.3 Apply signed forget barriers before import, including missing-target
  tombstones that refuse replay; verified by the retention exchange tests.

## 2. Application

- [x] 2.1 Add `mneme exchange export|import|trust`, configuration-directory key
  custody, explicit peer-key trust, shared-folder bounds and barrier-first
  import; verified by the CLI check and real-workspace acceptance suite.
- [x] 2.2 Add `ui/exchange` acceptance for either exchange order, forgotten-source
  replay, untrusted signatures, note identity, and reviewable retraction
  decisions; verified by all five required exchange cases.

## 3. Records and verification

- [x] 3.1 Add the `record-exchange` capability spec and change records; verified
  by strict OpenSpec validation.
- [x] 3.2 Run the engine, application, Octet and npm gates; results are recorded
  in the implementation report for this branch.
