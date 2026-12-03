//! Stable conversion input identity: source pins, derived records, and section anchors.

struct SourcePinParts<'a> {
    source: &'a str,
    revision: &'a str,
}

/// Upstream identity of an arXiv HTML conversion input.
pub(super) struct ArxivSource<'a> {
    pub(super) id: &'a str,
    pub(super) url: &'a str,
}

pub(super) fn parse_source_pin(named: &str) -> Result<mneme_core::SourcePin, crate::CliError> {
    let target = named
        .strip_prefix("mneme-pages:")
        .or_else(|| named.strip_prefix("mneme-image:"))
        .unwrap_or(named);
    let (source, revision) = target
        .split_once('/')
        .or_else(|| target.split_once('@'))
        .ok_or_else(|| {
            crate::CliError::Message(
                "source must be SOURCE/REVISION, SOURCE@REVISION, or mneme-pages:SOURCE/REVISION"
                    .to_owned(),
            )
        })?;
    canonical_source_pin(SourcePinParts { source, revision })
}

fn canonical_source_pin(
    parts: SourcePinParts<'_>,
) -> Result<mneme_core::SourcePin, crate::CliError> {
    let record = mneme_core::RecordId::from_hex(parts.source)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    let revision_id = mneme_core::RevisionId::from_hex(parts.revision)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    if parts.source != record.to_hex() || parts.revision != revision_id.to_hex() {
        return Err(crate::CliError::Message(
            "source IDs must be canonical lowercase hexadecimal".to_owned(),
        ));
    }
    Ok(mneme_core::SourcePin::new(record, revision_id))
}

pub(super) fn derived_record_id(seed: &str) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes(derived_id_bytes(&format!("record:{seed}")))
}

pub(super) fn derived_revision_id(seed: &str) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes(derived_id_bytes(&format!("revision:{seed}")))
}

fn derived_id_bytes(seed: &str) -> [u8; 16] {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(seed.as_bytes());
    let mut out = [0_u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

pub(super) fn push_section(
    sections: &mut Vec<crate::pagescmd::epub::IrSection>,
    heading: String,
    level: u8,
    blocks: Vec<crate::pagescmd::epub::IrBlock>,
) {
    let id = make_section_id(&heading, sections.len());
    sections.push(crate::pagescmd::epub::IrSection {
        id,
        heading,
        level,
        blocks,
    });
}

fn make_section_id(heading: &str, index: usize) -> String {
    let base = mneme_notes::linking::slug(heading);
    if base.is_empty() {
        format!("section-{index}")
    } else {
        format!("{base}-{index}")
    }
}
