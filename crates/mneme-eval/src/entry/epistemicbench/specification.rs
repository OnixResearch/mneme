//! The deterministic specification a report is produced under: the suite,
//! the roster version, the dimensions and tiers, the corpus and the harness.
//! Its canonical JSON is what `spec_digest` binds, so a change to the
//! benchmark's sources, its lockfile or its corpus changes the digest.

/// The harness that produced a report: this crate's version, the BLAKE3
/// digest of the benchmark's own source files and of the dependency lockfile.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessIdentity {
    pub crate_version: String,
    /// `blake3:` digest of the `epistemicbench` sources, the command and the
    /// shared measurement helpers it reports through.
    pub source_digest: String,
    /// `blake3:` digest of the workspace `Cargo.lock`.
    pub lock_digest: String,
}

/// The synthetic scaling corpus: its generator and the digest of every note
/// the specified tiers generate.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorpusIdentity {
    pub generator: String,
    pub manifest_digest: String,
}

/// The deterministic specification the report was produced under.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuiteSpec {
    /// What this suite is, and is not.
    pub suite: String,
    /// The version of the required-check roster the report is checked against.
    pub roster_version: String,
    /// The five epistemic dimensions, in run order.
    pub dimensions: Vec<String>,
    /// The scaling tiers, in notes per tier.
    pub tiers: Vec<u64>,
    /// The seed of the synthetic scaling corpus.
    pub seed: u64,
    /// Warm lexical recall probes requested per tier.
    pub recall_queries: u64,
    /// Support retractions requested per tier.
    pub retractions: u64,
    /// The engine revision the build pins.
    pub engine: String,
    pub harness: HarnessIdentity,
    pub corpus: CorpusIdentity,
    /// Benchmark axes this report did not execute.
    pub unexecuted_axes: Vec<String>,
}

/// Whether `text` is one exact semantic version `MAJOR.MINOR.PATCH`, with an
/// optional `-pre-release` and `+build` of ASCII letters, digits, `.` and
/// `-`. Ranges (`^1.2`, `>=1`, `~1.2.3`), wildcards and moving labels such as
/// `latest` or `main` are not versions.
pub fn is_release(text: &str) -> bool {
    let (version, build) = text.split_once('+').unwrap_or((text, ""));
    let (core, pre_release) = version.split_once('-').unwrap_or((version, ""));
    let numbers: Vec<&str> = core.split('.').collect();
    let is_number = |part: &&str| {
        let is_digits = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        is_digits && (*part == "0" || !part.starts_with('0'))
    };
    let is_label = |label: &str| {
        label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
    };
    let has_labels = is_label(pre_release) && is_label(build);
    let is_closed = !(text.ends_with('-') || text.ends_with('+'));
    numbers.len() == 3 && numbers.iter().all(is_number) && has_labels && is_closed
}

/// Whether `text` is a full lower-case hexadecimal Git commit identity:
/// 40 digits (SHA-1) or 64 (SHA-256).
pub fn is_commit(text: &str) -> bool {
    let is_full = text.len() == 40 || text.len() == 64;
    is_full
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    #[test]
    fn exact_releases_are_versions() {
        for text in ["0.1.0", "1.2.3", "10.20.30", "1.0.0-rc.1", "1.0.0+build.5"] {
            assert!(super::is_release(text), "{text}");
        }
    }

    #[test]
    fn ranges_labels_and_partial_versions_are_not() {
        for text in [
            "", "?", "^1.2.3", ">=1.2.3", "~1.2.3", "1.2", "1.2.*", "01.2.3", "1.2.3-", "latest",
            "main", "1.2.3 ",
        ] {
            assert!(!super::is_release(text), "{text:?}");
        }
    }

    #[test]
    fn only_full_lower_case_hex_is_a_commit() {
        assert!(super::is_commit(&"a".repeat(40)));
        assert!(super::is_commit(&"0".repeat(64)));
        for text in ["", "?", "50aa72f", &"A".repeat(40), &"g".repeat(40)] {
            assert!(!super::is_commit(text), "{text:?}");
        }
    }
}
