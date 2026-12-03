//! The pinned Noble revisions the measurement request binds.
//!
//! These identify the source, net contract, lowering, rewrite rules,
//! representation and request schema behind a measurement; keeping them in one
//! module makes the pin visible without crowding the request types.

/// Noble source revision the measured executable is built from.
pub const NOBLE_SOURCE_REVISION: &str = "62bc01091fea653e2f9e6df7572e7989944c71c6";
/// Revision-3 graph-to-net contract selected by Noble.
pub const NET_CONTRACT_REVISION: &str = "ngraph-net-i64/3";
/// Noble's canonical graph-to-net lowering revision.
pub const LOWERING_REVISION: &str = "ngraph-net-i64-lowering/0";
/// Noble's revision-3 arithmetic/fanout/erasure rules.
pub const RULE_REVISION: &str = "noble-net-i64-rules/3";
/// Noble's bounded arena representation used by the selected runner.
pub const REPRESENTATION_REVISION: &str = "noble-net-arena/1";
