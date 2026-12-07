//! Epistemic inspection of project memory: where a conclusion stood at a past
//! recorded revision, and what it stands on.
//!
//! [`timeline`] is the bitemporal scrub cursor over committed revisions and an
//! optional valid-time instant; live is distinct from every exact stop.
//! [`support`] is the bounded support graph over sources, excerpts, claims,
//! episodes, decisions and derived summaries, with each node's structural
//! ancestry, the corroboration credited to it, and a counterfactual "what if
//! retracted?" partition of its downstream conclusions.
//!
//! Both are pure values: every transition returns a new value, no function
//! performs I/O or reads a clock, and the engine stays the owner of what is
//! eligible to be shown. A caller builds these values only from records it is
//! already allowed to disclose.

pub mod support;
pub mod timeline;
