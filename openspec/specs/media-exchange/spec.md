# media-exchange Specification

## Purpose
Media exchange carries recordings and other originals too large for a signed exchange bundle beside it, through the shared exchange folder, as chunks the receiving vault checks one by one against the bundle's signed manifest and keeps outside the vault. An original arrives with its recognized text and every record that needs it only once it is whole and checks out; until then it is shown as arriving, never as retained. Transfers resume across imports and restarts without duplicates, and forgetting refuses a transfer in flight and every later delivery of it.

## Requirements

### Requirement: Large originals travel beside their signed bundle

An export SHALL write each original its bundle names without carrying as chunks under the device's directory, `assets/<digest>/<index>.chunk`, before the bundle, and SHALL report each such original with its digest, length and chunk count. An export whose originals all fit SHALL carry them inside a version 1 bundle.

#### Scenario: A recording larger than a bundle

- **WHEN** a device exports a 40 s recording of about 1.3 MB with its transcript
- **THEN** the bundle names the recording and the device's directory holds its chunks

#### Scenario: A short recording

- **WHEN** a device exports a 3 s recording
- **THEN** the recording travels inside a version 1 bundle and no chunk is written

### Requirement: An import receives what has arrived

An import SHALL offer every chunk the peer's directory holds for its bundles' originals to the workspace before importing those bundles, keeping each chunk that matches the digest its signed manifest gives that place. A chunk that does not match SHALL be reported and left for the peer to replace; a chunk not yet present SHALL be waited for. The import SHALL report the records waiting for originals, the originals refused, and each pending original's chunks held of its total.

#### Scenario: A damaged and a missing chunk

- **WHEN** one chunk file of a recording is damaged and another has not arrived
- **THEN** the import reports the damaged chunk, keeps the others, and the recording waits

### Requirement: An original arriving is never shown as retained

A recording or other original whose chunks are not all held, and every record that depends on it including its recognized text, SHALL stay out of the vault. The Media tab SHALL show such an original of the vault's own scope as arriving, with the parts held of its total, without playback or text, and SHALL show it retained, with the passages its device recognized, only once every chunk and then the whole original check out.

#### Scenario: The last chunk arrives

- **WHEN** a recording's last chunk reaches a vault that holds the others
- **THEN** the next import publishes the recording with its transcript and passages, and it plays

### Requirement: Transfers resume without duplicates

Received chunks SHALL be kept across imports and restarts until their original is published, so a transfer resumes where it stopped. A chunk received again, or an import repeated after publication, SHALL change nothing.

#### Scenario: A repeated import

- **WHEN** an import is repeated after a recording arrived
- **THEN** nothing new is imported and the recording's passages appear once

### Requirement: Transfers start only within the pending bound

A transfer SHALL start only when its whole original fits within the workspace's pending bound beside the room every started transfer holds, so a started transfer can always finish. An original that cannot start SHALL wait while the import receives every other original and imports its records, and the import SHALL report that the bound was reached.

#### Scenario: A transfer that cannot start

- **WHEN** one recording's transfer cannot start within the pending bound while another recording's transfer has started
- **THEN** the started recording arrives in the same import, the other waits with none of its chunks kept, and the import reports the bound reached

### Requirement: Forgetting reaches a transfer in flight

Forget barriers SHALL be applied before any chunk is offered. A chunk of an original forgotten on its device SHALL be refused, the chunks held for it removed and the original reported refused, and no later import, including of an older bundle, SHALL bring the original or its recognized text back.

#### Scenario: A recording forgotten while it travels

- **WHEN** a device forgets a recording another device is receiving, and every chunk later arrives
- **THEN** the receiving vault never holds the recording, nothing is pending, and its words are not found
