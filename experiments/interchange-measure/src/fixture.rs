//! Load and validate the frozen fixture through the live contract types.

pub fn read(path: &std::path::Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

pub fn parse(bytes: &[u8]) -> Result<crate::contract::types::Investigation, String> {
    let investigation: crate::contract::types::Investigation = serde_json::from_slice(bytes)
        .map_err(|error| format!("fixture does not decode as the live investigation: {error}"))?;
    investigation.validate()?;
    require_no_native_acceptance(&investigation)?;
    Ok(investigation)
}

/// This measurement never reads or writes a native authority. The fixture must
/// stay local-research-only and must not smuggle in an accepted ADR.
fn require_no_native_acceptance(
    investigation: &crate::contract::types::Investigation,
) -> Result<(), String> {
    if !investigation.adrs.is_empty() {
        return Err("the interchange fixture must not carry native ADR receipts".to_owned());
    }
    let mut decisions = 0;
    for decision in &investigation.decisions {
        if decision.kind != crate::contract::types::ChoiceKind::LocalResearch {
            return Err(format!(
                "decision {} is not local research; the measurement cannot accept native authority",
                decision.id
            ));
        }
        decisions += 1;
    }
    if decisions != 2 {
        return Err(format!(
            "the fixture must retain exactly two attributed choices, found {decisions}"
        ));
    }
    Ok(())
}
