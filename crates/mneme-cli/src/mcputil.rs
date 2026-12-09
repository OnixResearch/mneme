//! Shared MCP request validation, schema construction, and enum display
//! helpers used across `mneme-cli` library and binary surfaces.

/// Verify that `contract_version` is present as a non-negative integer and
/// matches `expected`.
pub fn check_contract_version(
    object: &serde_json::Map<String, serde_json::Value>,
    expected: u64,
) -> Result<(), mneme_api::ApiError> {
    let version = object
        .get("contract_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| {
            mneme_api::ApiError::invalid("contract_version must be a non-negative integer")
        })?;
    if version != expected {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::UnsupportedVersion,
            format!("unsupported contract_version {version}; supported version is {expected}"),
        ));
    }
    Ok(())
}

/// Ensure an explicit actor argument, if supplied, matches the authenticated
/// session principal.
pub fn bound_actor(principal: &str, explicit: Option<&str>) -> Result<String, mneme_api::ApiError> {
    if let Some(actor) = explicit
        && actor != principal
    {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            "actor must match the authenticated session principal",
        ));
    }
    Ok(principal.to_owned())
}

/// Parse a `class:local` scope label into a [`mneme_core::ScopeId`].
pub fn parse_scope_label(text: &str) -> Result<mneme_core::ScopeId, mneme_api::ApiError> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| mneme_api::ApiError::invalid("scope must be class:local"))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("unknown scope class {class}")))?;
    mneme_core::ScopeId::new(class, local).map_err(mneme_api::ApiError::invalid)
}

/// Extract a required string field from an MCP JSON argument object.
pub fn required_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<&'a str, mneme_api::ApiError> {
    object
        .get(field)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))
}

/// Extract a required trimmed non-empty string bounded to `max_bytes`.
pub fn required_bounded_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
    max_bytes: u32,
) -> Result<&'a str, mneme_api::ApiError> {
    let text = required_str(object, field)?;
    validate_bounded_str(text, field, max_bytes)
}

/// Extract an optional trimmed non-empty string bounded to `max_bytes`.
pub fn optional_bounded_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
    max_bytes: u32,
) -> Result<Option<&'a str>, mneme_api::ApiError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
    validate_bounded_str(text, field, max_bytes).map(Some)
}

fn validate_bounded_str<'a>(
    text: &'a str,
    field: &str,
    max_bytes: u32,
) -> Result<&'a str, mneme_api::ApiError> {
    let trimmed = text.trim();
    let max_len = usize::try_from(max_bytes)
        .map_err(|_| mneme_api::ApiError::invalid(format!("{field} limit is out of range")))?;
    if trimmed.is_empty() || trimmed.len() > max_len {
        return Err(mneme_api::ApiError::invalid(format!(
            "{field} must be non-empty and at most {max_bytes} bytes"
        )));
    }
    Ok(trimmed)
}

/// Extract an optional positive `u32` bounded to `1..=max`, defaulting to `default`.
pub fn optional_bounded_u32(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    default: u32,
    max: u32,
) -> Result<u32, mneme_api::ApiError> {
    let Some(value) = object.get(field) else {
        return Ok(default);
    };
    let raw = value.as_u64().ok_or_else(|| {
        mneme_api::ApiError::invalid(format!("{field} must be a positive integer"))
    })?;
    let parsed = u32::try_from(raw)
        .map_err(|_| mneme_api::ApiError::invalid(format!("{field} exceeds u32 range")))?;
    if parsed == 0 || parsed > max {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{field} must be between 1 and {max}"),
        ));
    }
    Ok(parsed)
}

/// Common MCP tool schema properties shared by versioned scoped tool contracts.
pub fn base_properties(max_key_bytes: u32) -> serde_json::Map<String, serde_json::Value> {
    let mut props = serde_json::Map::new();
    props.insert(
        "contract_version".to_owned(),
        serde_json::json!({
            "type": "integer",
            "const": 1,
            "description": "Required typed-tool contract version. Version 1 is supported."
        }),
    );
    props.insert(
        "request_id".to_owned(),
        serde_json::json!({
            "type": "string",
            "minLength": 1,
            "maxLength": max_key_bytes
        }),
    );
    props.insert(
        "scope".to_owned(),
        serde_json::json!({
            "type": "string",
            "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$"
        }),
    );
    props
}

/// Stable lower-case name for an assertion [`mneme_memory::Stance`].
pub const fn stance_name(stance: mneme_memory::Stance) -> &'static str {
    match stance {
        mneme_memory::Stance::Affirm => "affirm",
        mneme_memory::Stance::Deny => "deny",
        mneme_memory::Stance::Hypothesis => "hypothesis",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_version_and_bounds_validate_inputs() {
        let mut object = serde_json::Map::new();
        object.insert("contract_version".to_owned(), serde_json::json!(1));
        object.insert("name".to_owned(), serde_json::json!("  demo  "));
        object.insert("limit".to_owned(), serde_json::json!(5));

        assert!(check_contract_version(&object, 1).is_ok());
        assert!(check_contract_version(&object, 2).is_err());
        assert_eq!(required_bounded_str(&object, "name", 16).ok(), Some("demo"));
        assert_eq!(optional_bounded_u32(&object, "limit", 10, 20).ok(), Some(5));
        assert_eq!(
            optional_bounded_u32(&object, "missing", 10, 20).ok(),
            Some(10)
        );
        assert!(parse_scope_label("project:alpha").is_ok());
        assert!(parse_scope_label("invalid").is_err());
        assert_eq!(bound_actor("alice", None).ok().as_deref(), Some("alice"));
        assert!(bound_actor("alice", Some("bob")).is_err());
        assert_eq!(stance_name(mneme_memory::Stance::Affirm), "affirm");
        assert_eq!(stance_name(mneme_memory::Stance::Deny), "deny");
        assert_eq!(stance_name(mneme_memory::Stance::Hypothesis), "hypothesis");
    }
}
