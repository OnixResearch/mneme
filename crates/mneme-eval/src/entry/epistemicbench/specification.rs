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

/// Whether `text` is one exact Semantic Versioning 2.0.0 version:
/// `MAJOR.MINOR.PATCH`, each a number without leading zeroes, then an
/// optional `-` pre-release and an optional `+` build, each a `.`-separated
/// list of non-empty identifiers of ASCII letters, digits and `-`. A numeric
/// pre-release identifier has no leading zero; a build identifier may.
/// Ranges (`^1.2`, `>=1`, `~1.2.3`), wildcards and moving labels such as
/// `latest` or `main` are not versions.
pub fn is_release(text: &str) -> bool {
    let (version, build) = match text.split_once('+') {
        Some((version, build)) => (version, Some(build)),
        None => (text, None),
    };
    let (core, pre_release) = match version.split_once('-') {
        Some((core, pre_release)) => (core, Some(pre_release)),
        None => (version, None),
    };
    let numbers: Vec<&str> = core.split('.').collect();
    let is_core = numbers.len() == 3 && numbers.iter().all(|number| is_numeric(number));
    let is_pre_release = pre_release.is_none_or(|labels| {
        labels
            .split('.')
            .all(|label| is_identifier(label) && (!is_digits(label) || is_numeric(label)))
    });
    let is_build = build.is_none_or(|labels| labels.split('.').all(is_identifier));
    is_core && is_pre_release && is_build
}

/// Whether `text` is a non-empty run of ASCII digits.
fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `text` is a SemVer numeric identifier: digits without a leading zero.
fn is_numeric(text: &str) -> bool {
    is_digits(text) && (text == "0" || !text.starts_with('0'))
}

/// Whether `text` is a non-empty SemVer identifier of ASCII letters, digits
/// and `-`.
fn is_identifier(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// Whether `hex` is the 64 lower-case hexadecimal digits of a 256-bit digest.
pub fn is_hex_digest(hex: &str) -> bool {
    hex.len() == 64
        && hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Whether `text` is `blake3:` followed by 64 lower-case hexadecimal digits.
pub fn is_blake3_digest(text: &str) -> bool {
    text.strip_prefix("blake3:").is_some_and(is_hex_digest)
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
        for text in [
            "0.1.0",
            "1.2.3",
            "10.20.30",
            "1.0.0-rc.1",
            "1.0.0+build.5",
            "1.0.0-0",
            "1.0.0-0a.x-y",
            "1.0.0-alpha-1+001.sha-5",
        ] {
            assert!(super::is_release(text), "{text}");
        }
    }

    #[test]
    fn ranges_labels_and_partial_versions_are_not() {
        for text in [
            "",
            "?",
            "^1.2.3",
            ">=1.2.3",
            "~1.2.3",
            "1.2",
            "1.2.*",
            "01.2.3",
            "1.2.3-",
            "latest",
            "main",
            "1.2.3 ",
            "1.2.3+",
            "1.2.3-a+b+c",
        ] {
            assert!(!super::is_release(text), "{text:?}");
        }
    }

    #[test]
    fn a_numeric_pre_release_identifier_with_a_leading_zero_is_not_a_version() {
        for text in ["1.2.3-01", "1.2.3-rc.01", "1.2.3-00"] {
            assert!(!super::is_release(text), "{text:?}");
        }
    }

    #[test]
    fn an_empty_pre_release_or_build_identifier_is_not_a_version() {
        for text in [
            "1.2.3-alpha..1",
            "1.2.3-.alpha",
            "1.2.3-alpha.",
            "1.2.3+build..5",
            "1.2.3+.5",
        ] {
            assert!(!super::is_release(text), "{text:?}");
        }
    }

    #[test]
    fn a_blake3_digest_names_its_algorithm() {
        let hex = "a".repeat(64);
        assert!(super::is_blake3_digest(&format!("blake3:{hex}")));
        assert!(!super::is_blake3_digest(&format!("sha256:{hex}")));
        assert!(!super::is_blake3_digest(&format!(
            "blake3:{}",
            "A".repeat(64)
        )));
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
