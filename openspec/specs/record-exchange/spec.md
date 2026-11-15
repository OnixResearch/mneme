# record-exchange Specification

## Purpose
Exchange authored memory records and their source material between independent device workspaces without copying SQLite state. Trusted imports remain reviewable, and signed forget barriers prevent replay of erased material.

## Requirements

### Requirement: Devices export signed authored records

A device SHALL export bounded, canonical Ed25519-signed bundles of its own authored records and required source bytes to its directory in the shared exchange folder. Its private key SHALL remain in the configuration directory, outside the vault and exchange folder.

#### Scenario: Export with a device key

- **WHEN** a device exports its workspace records
- **THEN** it writes a signed bundle under its own exchange directory without writing its secret key there

### Requirement: Imports require host-owned peer trust

The importer SHALL authenticate every bundle using a locally configured issuer public key and SHALL reject untrusted or invalid bundles before changing workspace state.

#### Scenario: Unknown device signs a bundle

- **WHEN** a bundle names an issuer absent from local trust policy
- **THEN** the importer refuses it without committing records

### Requirement: Exchange converges without bouncing imported records

Import SHALL be idempotent by record and revision content identity, SHALL preserve decisions as archival records, and SHALL leave imported assertions proposed for local review.

#### Scenario: Two devices exchange in either order

- **WHEN** two workspaces import each other's signed bundles in either order
- **THEN** both retain the same claims and repeated imports add no duplicate support

### Requirement: Forget barriers prevent replay

An importer SHALL apply every authenticated forget barrier before importing records, and a committed barrier SHALL block later or replayed bundles from restoring forgotten source content or dependent assertions.

#### Scenario: A forgotten source is replayed

- **WHEN** the receiver imports a forget barrier and later receives an older bundle for that source
- **THEN** the source remains erased and its dependent claim remains withdrawn

### Requirement: Note references use shared content identity

An exchange SHALL resolve note-local references by canonical vault-relative path and exact content digest, and SHALL refuse missing or ambiguous matches rather than guessing local record identities.

#### Scenario: Note identity differs between devices

- **WHEN** a signed record refers to a note whose device-local ids differ but whose path and content digest match
- **THEN** the importer maps the reference to the local note records
