//! Consumer admission of Lattice pure interaction-net results.
//!
//! Lattice's opt-in `lattice::inet` worker profile evaluates one two-input
//! wrapping-I64 program through the pinned Noble net and publishes a
//! `lattice.pure-inet-result.v1` document. The document carries an opaque
//! `consumer_binding` that Lattice echoes but never interprets: the consumer
//! owns it. This module is Mneme's side of that contract.
//!
//! Before a request is handed to Lattice, [`workspace::prepare`] records a
//! [`request::BindingRecord`]: the authorized snapshot, the feature/result
//! schema, the caller's authorization and the eligibility (erasure)
//! generation the inputs were derived under, plus the exact program, inputs
//! and producer identities. Its BLAKE3 identity is the `consumer_binding`
//! sent to Lattice. Admission, [`decision::admit`], is a pure decision over
//! that record, the returned document and the bindings that are current when
//! the result is about to be used: an otherwise valid result whose snapshot,
//! schema, authorization or erasure binding has been superseded is refused
//! with each superseded binding named.
//!
//! This is part of the optional `inet-compute` experiment family. No recall,
//! ranking or memory operation calls it, and admitting a result enables no
//! backend.

pub mod contract;
pub mod decision;
mod document;
pub mod request;
#[cfg(test)]
mod tests;
pub mod workspace;
