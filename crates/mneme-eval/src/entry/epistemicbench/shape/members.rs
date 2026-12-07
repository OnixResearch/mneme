//! Repeated JSON member names and impossible cardinalities, found in the raw
//! report bytes before parsing.
//!
//! A JSON parser that builds a map keeps one of two members with the same
//! name and silently drops the other, so a document holding `"format"` twice
//! would be read one way by a first-member reader and another way by the
//! verifier. [`repeated`] walks the bytes once, iteratively, keeping each open
//! object's decoded member names and the member being read, and names the
//! members that repeat within one object at any depth. An escaped and a
//! literal spelling of one name are the same name. The same walk refuses a
//! container no report holds before any parser expands it: an array of more
//! than [`super::MAX_ITEMS`] items, an object of more than
//! [`super::MAX_MEMBERS`] members, more than [`super::MAX_VALUES`] values in
//! all, or nesting deeper than [`MAX_DEPTH`]. Malformed JSON is left to the
//! parser that reads the bytes next.
//!
//! The work and memory a diagnostic costs are bounded: a JSON path is
//! rendered only once it names a defect, each rendered path holds at most
//! [`MAX_PATH_BYTES`] bytes with its cut marker, and the walk reports into
//! the shared [`super::Diagnostics`] budget, stopping once it is spent or a
//! cardinality is refused.

/// The deepest nesting the walk follows.
const MAX_DEPTH: usize = 128;

/// The longest JSON path one defect renders, in bytes, its cut marker
/// included.
const MAX_PATH_BYTES: usize = 256;

/// One open JSON container.
enum Open {
    /// An object: the member names seen in it, whether the next string is a
    /// member name, the member whose value is being read, and how many
    /// members it has begun.
    Object {
        names: std::collections::BTreeSet<String>,
        expects_name: bool,
        member: Option<String>,
        members: usize,
    },
    /// An array and the position of the element being read.
    Array { position: usize },
}

/// Whether the walk goes on after one byte, and from where.
enum Step {
    Next(usize),
    Stop,
}

/// Report every repeated member name in `bytes` into `diagnostics`, each
/// named by the path of its object, and refuse an impossible cardinality;
/// nothing is reported when every object names each member once and every
/// container is within its bounds.
pub(super) fn repeated(bytes: &[u8], diagnostics: &mut super::Diagnostics) {
    let mut stack: Vec<Open> = Vec::with_capacity(16);
    let mut cursor = 0_usize;
    let mut values = 0_usize;
    for _step in 0..bytes.len() {
        let Some(&byte) = bytes.get(cursor) else {
            break;
        };
        if matches!(byte, b'{' | b'[' | b',') {
            values = values.saturating_add(1);
        }
        let step = if values > super::MAX_VALUES {
            diagnostics.push(format_args!(
                "the report holds more than {} values",
                super::MAX_VALUES
            ));
            Step::Stop
        } else {
            step(bytes, (cursor, byte), (&mut stack, &mut *diagnostics))
        };
        let Step::Next(next) = step else {
            break;
        };
        cursor = next;
    }
    debug_assert!(stack.len() <= MAX_DEPTH, "the walk stayed within its depth");
    debug_assert!(values <= bytes.len(), "a value takes a byte");
}

/// The walk's effect of the byte at `cursor`.
fn step(
    bytes: &[u8],
    (cursor, byte): (usize, u8),
    (stack, diagnostics): (&mut Vec<Open>, &mut super::Diagnostics),
) -> Step {
    debug_assert!(cursor < bytes.len(), "the byte is in the input");
    debug_assert!(stack.len() <= MAX_DEPTH, "the walk stayed within its depth");
    let next = cursor.saturating_add(1);
    match byte {
        b'"' => {
            let end = string_end(bytes, cursor);
            let repeated = bytes
                .get(cursor..end)
                .and_then(|lexeme| name(stack, lexeme));
            let is_walking_on = repeated.is_none_or(|path| {
                diagnostics.push(format_args!(
                    "{path} is repeated; a member name may appear once per object"
                ))
            });
            if is_walking_on {
                Step::Next(end)
            } else {
                Step::Stop
            }
        }
        b'{' | b'[' if stack.len() >= MAX_DEPTH => {
            diagnostics.push(format_args!(
                "the report nests deeper than {MAX_DEPTH} levels"
            ));
            Step::Stop
        }
        b'{' | b'[' => {
            stack.push(open(byte));
            Step::Next(next)
        }
        b'}' | b']' => {
            stack.pop();
            Step::Next(next)
        }
        b',' => match separate(stack) {
            Some(crowded) => {
                diagnostics.push(format_args!("{} {crowded}", path(stack, None)));
                Step::Stop
            }
            None => Step::Next(next),
        },
        b':' => {
            assign(stack);
            Step::Next(next)
        }
        _ => Step::Next(next),
    }
}

/// The container `byte` opens.
fn open(byte: u8) -> Open {
    if byte == b'{' {
        Open::Object {
            names: std::collections::BTreeSet::new(),
            expects_name: true,
            member: None,
            members: 1,
        }
    } else {
        Open::Array { position: 0 }
    }
}

/// The offset just past the string whose opening quote is at `start`, or the
/// end of the bytes when it is not closed.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let mut cursor = start.saturating_add(1);
    for _step in 0..bytes.len() {
        match bytes.get(cursor) {
            None => return bytes.len(),
            Some(b'\\') => cursor = cursor.saturating_add(2),
            Some(b'"') => return cursor.saturating_add(1),
            Some(_other) => cursor = cursor.saturating_add(1),
        }
    }
    bytes.len()
}

/// Record a string that names a member of the innermost object; a repeated
/// name returns its path, rendered only then.
fn name(stack: &mut [Open], lexeme: &[u8]) -> Option<String> {
    let Some(Open::Object {
        names,
        expects_name: true,
        ..
    }) = stack.last()
    else {
        return None;
    };
    debug_assert!(lexeme.starts_with(b"\""), "a name is a string lexeme");
    let decoded: String = serde_json::from_slice(lexeme).ok()?;
    let is_repeated = names.contains(&decoded);
    let repeated = is_repeated.then(|| path(stack, Some(&decoded)));
    if let Some(Open::Object { names, member, .. }) = stack.last_mut() {
        if !is_repeated {
            names.insert(decoded.clone());
        }
        *member = Some(decoded);
    }
    debug_assert!(
        repeated.as_ref().is_none_or(|path| path.starts_with('$')),
        "a repeated name is named by its path"
    );
    repeated
}

/// A `,` starts the next member of an object or the next element of an
/// array; what the innermost container then holds too many of, if anything.
fn separate(stack: &mut [Open]) -> Option<String> {
    match stack.last_mut() {
        Some(Open::Object {
            expects_name,
            members,
            ..
        }) => {
            *expects_name = true;
            *members = members.saturating_add(1);
            (*members > super::MAX_MEMBERS)
                .then(|| format!("holds more than {} members", super::MAX_MEMBERS))
        }
        Some(Open::Array { position }) => {
            *position = position.saturating_add(1);
            (*position >= super::MAX_ITEMS)
                .then(|| format!("holds more than {} items", super::MAX_ITEMS))
        }
        None => None,
    }
}

/// A `:` ends a member name; the next string is its value.
fn assign(stack: &mut [Open]) {
    if let Some(Open::Object { expects_name, .. }) = stack.last_mut() {
        *expects_name = false;
    }
}

/// The JSON path of the innermost open container, or of its member `name`
/// when given, member names escaped, at most [`MAX_PATH_BYTES`] bytes with
/// its cut marker.
fn path(stack: &[Open], name: Option<&str>) -> String {
    let enclosing = stack.split_last().map_or(stack, |(_innermost, rest)| rest);
    let mut path = super::Bounded::new(MAX_PATH_BYTES);
    let write = std::fmt::Write::write_fmt;
    let written = std::fmt::Write::write_char(&mut path, '$')
        .and_then(|()| {
            enclosing.iter().try_for_each(|open| {
                if let Open::Array { position } = open {
                    write(&mut path, format_args!("[{position}]"))
                } else if let Open::Object {
                    member: Some(member),
                    ..
                } = open
                {
                    write(&mut path, format_args!(".{}", member.escape_debug()))
                } else {
                    std::fmt::Write::write_str(&mut path, ".?")
                }
            })
        })
        .and_then(|()| {
            name.map_or(Ok(()), |name| {
                write(&mut path, format_args!(".{}", name.escape_debug()))
            })
        });
    debug_assert_eq!(written.is_err(), path.is_cut, "only a cut path fails");
    let path = path.finish();
    debug_assert!(path.len() <= MAX_PATH_BYTES, "the path stayed bounded");
    path
}

#[cfg(test)]
mod tests {
    /// The defects the walk reports for `bytes`.
    fn walked(bytes: &[u8]) -> Vec<String> {
        let mut diagnostics = super::super::Diagnostics::new();
        super::repeated(bytes, &mut diagnostics);
        diagnostics.into_defects()
    }

    /// An object whose member `name` appears `times` times.
    fn repeating(name: &str, times: usize) -> String {
        let members = vec![format!("\"{name}\":1"); times].join(",");
        format!("{{{members}}}")
    }

    #[test]
    fn a_member_repeated_at_the_top_is_named() {
        let found = walked(br#"{"format":"x","spec":{},"format":"y"}"#);
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn a_member_repeated_deep_in_an_array_is_named_by_its_path() {
        let found = walked(br#"{"a":[{"b":1},{"c":{"d":1,"d":2}}]}"#);
        assert_eq!(
            found,
            ["$.a[1].c.d is repeated; a member name may appear once per object"]
        );
    }

    #[test]
    fn an_escaped_spelling_is_the_same_name() {
        let found = walked(br#"{"format":1,"\u0066ormat":2}"#);
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn equal_names_in_sibling_objects_and_string_values_are_not_repeats() {
        let found = walked(br#"{"a":{"k":"k"},"b":{"k":"a"},"c":["a","a"]}"#);
        assert_eq!(found, Vec::<String>::new());
    }

    #[test]
    fn a_repeated_name_with_a_newline_is_escaped() {
        let found = walked(b"{\"a\\nb\":1,\"a\\nb\":2}");
        assert_eq!(
            found,
            ["$.a\\nb is repeated; a member name may appear once per object"]
        );
    }

    #[test]
    fn a_cut_path_holds_at_most_its_byte_limit_with_the_marker() {
        let limit_bytes = super::MAX_PATH_BYTES;
        for length in limit_bytes.saturating_sub(8)..=limit_bytes.saturating_add(8) {
            let json = format!("{{\"{}\":{{\"d\":1,\"d\":2}}}}", "n".repeat(length));
            let found = walked(json.as_bytes());
            let path = found
                .first()
                .and_then(|defect| defect.split(" is repeated").next())
                .unwrap_or_default();
            assert!(path.len() <= limit_bytes, "{length}: {} bytes", path.len());
            assert!(path.starts_with("$.n"), "{length}");
        }
    }

    #[test]
    fn exactly_the_budget_of_repeats_is_named_without_claiming_more() {
        let budget = super::super::MAX_DIAGNOSTICS;
        let found = walked(repeating("d", budget.saturating_add(1)).as_bytes());
        assert_eq!(found.len(), budget, "{budget} repeats and no more");
        assert!(found.iter().all(|defect| defect.contains("is repeated")));
    }

    #[test]
    fn the_walk_stops_after_naming_its_defect_budget() {
        let budget = super::super::MAX_DIAGNOSTICS;
        let found = walked(repeating("d", budget.saturating_add(2)).as_bytes());
        assert_eq!(found.len(), budget.saturating_add(1));
        let last = found.last().map_or("", String::as_str);
        assert_eq!(
            last,
            "the check stopped after reporting 32 defects; at least 1 more were found"
        );
    }

    #[test]
    fn a_wide_array_or_object_is_refused_before_it_is_parsed() {
        let items = vec!["0"; super::super::MAX_ITEMS.saturating_add(1)].join(",");
        let found = walked(format!("{{\"a\":[{items}]}}").as_bytes());
        assert_eq!(found, ["$.a holds more than 64 items"]);
        let wide = (0..=super::super::MAX_MEMBERS)
            .map(|member| format!("\"m{member}\":0"))
            .collect::<Vec<_>>()
            .join(",");
        let found = walked(format!("{{\"o\":{{{wide}}}}}").as_bytes());
        assert_eq!(found, ["$.o holds more than 64 members"]);
        let full = vec!["0"; super::super::MAX_ITEMS].join(",");
        assert_eq!(walked(format!("[{full}]").as_bytes()), Vec::<String>::new());
    }
}
