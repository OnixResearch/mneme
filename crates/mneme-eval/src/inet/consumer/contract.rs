//! Fixed identifiers shared with Lattice and the pinned Noble producer.

/// Format discriminator of a binding record.
pub const BINDING_FORMAT: &str = "mneme.inet-consumer-binding";
/// Schema version of a binding record.
pub const BINDING_VERSION: u32 = 1;
/// BLAKE3 key-derivation context of the consumer binding identity.
pub const BINDING_IDENTITY_CONTEXT: &str = "mneme.inet-consumer-binding.v1";
/// The snapshot feature extraction this consumer applies.
pub const FEATURE_SCHEMA: &str = "mneme.inet-snapshot-features/1";
/// The Lattice result document schema this consumer admits.
pub const RESULT_SCHEMA: &str = "lattice.pure-inet-result.v1";
/// The Noble source revision Lattice's profile is qualified against.
pub const PRODUCER_REVISION: &str = "2677ec88ddb1600d42bbea8d14409c45e39edc95";
/// Noble's graph-to-net contract named in the Lattice result binding.
pub const NET_CONTRACT: &str = "ngraph-net-i64/3";
/// Noble's rule table named in the Lattice result binding.
pub const RULE_TABLE: &str = "noble-net-i64-rules/3";
/// The frozen score program, `7*x + 3*y`, in Noble's extracted graph form;
/// byte-identical to `fixtures/inet/score.ngraph` and inside Lattice's
/// admitted canonical subset.
pub const SCORE_PROGRAM: &str = "ngraph-ir/0 ngraph-i64/0\nsubject extracted bc290982c9c15c8f7acf454e1ef1f083ada26a96e5622be63db4bdc9a5dcf98a closure -\nslot input i64\nslot input i64\n%0 = input 0\n%1 = input 1\n%2 = const i64 7\n%3 = i64.mul %0 %2\n%4 = const i64 3\n%5 = i64.mul %1 %4\n%6 = i64.add %3 %5\nout %6\n";
/// Inclusive upper bound of each feature; features are never clamped.
pub const MAXIMUM_FEATURE: i64 = 1_000_000;
/// Lattice's profile ceilings, sent unchanged as the invocation's ceilings.
pub const LATTICE_CEILINGS: [(&str, u64); 4] = [
    ("fuel_interactions", 2_097_152),
    ("max_input_bytes", 1_048_576),
    ("max_retained_bytes", 67_108_864),
    ("max_output_bytes", 65_536),
];
