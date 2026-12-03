//! Lower the plain JSON dialect shared by rule bundles and REPL arguments.

#[derive(Clone, Copy)]
pub(crate) struct Diagnostics {
    null: &'static str,
    noninteger: &'static str,
}

pub(crate) const RULE_INPUT: Diagnostics = Diagnostics {
    null: "unexpected null value",
    noninteger: "only exact integer numbers supported",
};

pub(crate) const QUERY_INPUT: Diagnostics = Diagnostics {
    null: "null is only valid as a free position in constants",
    noninteger: "only exact integer numbers are supported",
};

type Entries = Vec<(mneme_core::Symbol, mneme_core::Value)>;
type Step<'a> = std::ops::ControlFlow<mneme_core::Value, Child<'a>>;

struct Child<'a> {
    value: &'a serde_json::Value,
    waiting: Container<'a>,
}

// Every container kind sets the shape of the decoded value.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Container<'a> {
    Sequence {
        tail: &'a [serde_json::Value],
        values: Vec<mneme_core::Value>,
    },
    Dictionary {
        key: &'a str,
        tail: serde_json::map::Iter<'a>,
        entries: Entries,
    },
}

impl<'a> Container<'a> {
    fn resume(self, value: mneme_core::Value) -> Step<'a> {
        // Every continuation variant must consume its child; a fallback would
        // silently drop nested values.
        match self {
            Self::Sequence { tail, mut values } => {
                values.push(value);
                sequence(tail, values)
            }
            Self::Dictionary {
                key,
                tail,
                mut entries,
            } => {
                entries.push((mneme_core::Symbol::from(key), value));
                dictionary(tail, entries)
            }
        }
    }
}

/// Visit children in input order with one continuation per open container.
pub(crate) fn lower(
    input: &serde_json::Value,
    diagnostics: Diagnostics,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let mut parents = Vec::new();
    let mut step = classify(input, diagnostics).map_err(mneme_api::ApiError::invalid)?;
    loop {
        match step {
            std::ops::ControlFlow::Continue(child) => {
                parents.reserve(1);
                parents.push(child.waiting);
                step = classify(child.value, diagnostics).map_err(mneme_api::ApiError::invalid)?;
            }
            std::ops::ControlFlow::Break(value) => match parents.pop() {
                Some(parent) => step = parent.resume(value),
                None => return Ok(value),
            },
        }
    }
}

fn classify(value: &serde_json::Value, diagnostics: Diagnostics) -> Result<Step<'_>, &'static str> {
    let scalar = match value {
        serde_json::Value::Null => return Err(diagnostics.null),
        serde_json::Value::Bool(value) => mneme_core::Value::Boolean(*value),
        serde_json::Value::Number(value) => {
            mneme_core::Value::integer(value.as_i64().ok_or(diagnostics.noninteger)?)
        }
        serde_json::Value::String(value) => mneme_core::Value::string(value.as_str()),
        serde_json::Value::Array(values) => {
            return Ok(sequence(values, Vec::with_capacity(values.len())));
        }
        serde_json::Value::Object(map) => return object(map),
    };
    Ok(std::ops::ControlFlow::Break(scalar))
}

fn object(map: &serde_json::Map<String, serde_json::Value>) -> Result<Step<'_>, &'static str> {
    if map.len() == 1 {
        if let Some(symbol) = map.get("$symbol").and_then(serde_json::Value::as_str) {
            return Ok(std::ops::ControlFlow::Break(mneme_core::Value::symbol(
                symbol,
            )));
        }
        if let Some(hex) = map.get("$record-id").and_then(serde_json::Value::as_str) {
            return Ok(std::ops::ControlFlow::Break(
                mneme_core::RecordId::from_hex(hex)?.to_value(),
            ));
        }
    }
    Ok(dictionary(map.iter(), Vec::with_capacity(map.len())))
}

fn sequence<'a>(tail: &'a [serde_json::Value], values: Vec<mneme_core::Value>) -> Step<'a> {
    match tail.split_first() {
        Some((value, tail)) => std::ops::ControlFlow::Continue(Child {
            value,
            waiting: Container::Sequence { tail, values },
        }),
        None => std::ops::ControlFlow::Break(mneme_core::Value::sequence(values)),
    }
}

fn dictionary(mut tail: serde_json::map::Iter<'_>, entries: Entries) -> Step<'_> {
    match tail.next() {
        Some((key, value)) => std::ops::ControlFlow::Continue(Child {
            value,
            waiting: Container::Dictionary { key, tail, entries },
        }),
        None => std::ops::ControlFlow::Break(mneme_core::Value::symbol_dictionary(entries)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn preserves_nested_value_and_symbol_identity() -> Result<(), mneme_api::ApiError> {
        let input = serde_json::json!([{"a": [false, {"$symbol": "x"}]}, [], 7, "x"]);
        let expected = mneme_core::Value::sequence(vec![
            mneme_core::Value::symbol_dictionary(vec![(
                mneme_core::Symbol::from("a"),
                mneme_core::Value::sequence(vec![
                    mneme_core::Value::Boolean(false),
                    mneme_core::Value::symbol("x"),
                ]),
            )]),
            mneme_core::Value::sequence(Vec::new()),
            mneme_core::Value::integer(7),
            mneme_core::Value::string("x"),
        ]);
        assert_eq!(super::lower(&input, super::RULE_INPUT)?, expected);
        assert_eq!(super::lower(&input, super::QUERY_INPUT)?, expected);
        Ok(())
    }

    #[test]
    fn nested_errors_keep_child_order_and_adapter_diagnostics() {
        let input = serde_json::json!([{"a": [null]}, 1.5]);
        assert!(matches!(
            super::lower(&input, super::RULE_INPUT),
            Err(error) if error.message == "unexpected null value"
        ));
        assert!(matches!(
            super::lower(&input, super::QUERY_INPUT),
            Err(error) if error.message == "null is only valid as a free position in constants"
        ));
    }
}
