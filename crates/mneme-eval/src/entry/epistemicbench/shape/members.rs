//! Repeated JSON member names, found in the raw report bytes before parsing.
//!
//! A JSON parser that builds a map keeps one of two members with the same
//! name and silently drops the other, so a document holding `"format"` twice
//! would be read one way by a first-member reader and another way by the
//! verifier. [`repeated`] walks the bytes once, iteratively, keeping each open
//! object's decoded member names and its JSON path, and names every member
//! that repeats within one object at any depth. An escaped and a literal
//! spelling of one name are the same name. Malformed JSON is left to the
//! parser that reads the bytes next.

/// The deepest nesting the walk follows.
const MAX_DEPTH: usize = 128;

/// One open JSON container.
enum Open {
    /// An object: the member names seen in it, whether the next string is a
    /// member name, and the member whose value is being read.
    Object {
        names: std::collections::BTreeSet<String>,
        expects_name: bool,
        member: Option<String>,
    },
    /// An array and the position of the element being read.
    Array { position: u64 },
}

/// Every repeated member name in `bytes`, each named by the path of its
/// object; empty when no object repeats a member.
pub(super) fn repeated(bytes: &[u8]) -> Vec<String> {
    let mut found = Vec::with_capacity(4);
    let mut stack: Vec<Open> = Vec::with_capacity(16);
    let mut cursor = 0_usize;
    for _step in 0..bytes.len() {
        let Some(&byte) = bytes.get(cursor) else {
            break;
        };
        let next = cursor.saturating_add(1);
        cursor = match byte {
            b'"' => {
                let end = string_end(bytes, cursor);
                if let Some(lexeme) = bytes.get(cursor..end) {
                    found.extend(name(&mut stack, lexeme));
                }
                end
            }
            b'{' | b'[' if stack.len() >= MAX_DEPTH => {
                found.push(format!("the report nests deeper than {MAX_DEPTH} levels"));
                break;
            }
            b'{' | b'[' => {
                stack.push(open(byte));
                next
            }
            b'}' | b']' => {
                stack.pop();
                next
            }
            b',' => {
                separate(&mut stack);
                next
            }
            b':' => {
                assign(&mut stack);
                next
            }
            _ => next,
        };
    }
    debug_assert!(stack.len() <= MAX_DEPTH, "the walk stayed within its depth");
    debug_assert!(
        cursor <= bytes.len().saturating_add(1),
        "the walk stayed in the bytes"
    );
    found
}

/// The container `byte` opens.
fn open(byte: u8) -> Open {
    if byte == b'{' {
        Open::Object {
            names: std::collections::BTreeSet::new(),
            expects_name: true,
            member: None,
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
/// name is returned as a defect.
fn name(stack: &mut [Open], lexeme: &[u8]) -> Option<String> {
    let path = path(stack);
    let Some(Open::Object {
        names,
        expects_name: true,
        member,
    }) = stack.last_mut()
    else {
        return None;
    };
    debug_assert!(lexeme.starts_with(b"\""), "a name is a string lexeme");
    let decoded: String = serde_json::from_slice(lexeme).ok()?;
    let is_new = names.insert(decoded.clone());
    let defect = (!is_new).then(|| {
        format!(
            "{path}.{} is repeated; a member name may appear once per object",
            decoded.escape_debug()
        )
    });
    debug_assert!(names.contains(&decoded), "every name is remembered");
    *member = Some(decoded);
    defect
}

/// A `,` starts the next member of an object or the next element of an array.
fn separate(stack: &mut [Open]) {
    match stack.last_mut() {
        Some(Open::Object { expects_name, .. }) => *expects_name = true,
        Some(Open::Array { position }) => *position = position.saturating_add(1),
        None => {}
    }
}

/// A `:` ends a member name; the next string is its value.
fn assign(stack: &mut [Open]) {
    if let Some(Open::Object { expects_name, .. }) = stack.last_mut() {
        *expects_name = false;
    }
}

/// The JSON path of the innermost open container, member names escaped.
fn path(stack: &[Open]) -> String {
    let enclosing = stack.split_last().map_or(stack, |(_innermost, rest)| rest);
    enclosing.iter().fold("$".to_owned(), |mut path, open| {
        if let Open::Array { position } = open {
            path.push_str(&format!("[{position}]"));
        } else if let Open::Object {
            member: Some(member),
            ..
        } = open
        {
            path.push_str(&format!(".{}", member.escape_debug()));
        } else {
            path.push_str(".?");
        }
        path
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_member_repeated_at_the_top_is_named() {
        let found = super::repeated(br#"{"format":"x","spec":{},"format":"y"}"#);
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn a_member_repeated_deep_in_an_array_is_named_by_its_path() {
        let found = super::repeated(br#"{"a":[{"b":1},{"c":{"d":1,"d":2}}]}"#);
        assert_eq!(
            found,
            ["$.a[1].c.d is repeated; a member name may appear once per object"]
        );
    }

    #[test]
    fn an_escaped_spelling_is_the_same_name() {
        let found = super::repeated(br#"{"format":1,"\u0066ormat":2}"#);
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn equal_names_in_sibling_objects_and_string_values_are_not_repeats() {
        let found = super::repeated(br#"{"a":{"k":"k"},"b":{"k":"a"},"c":["a","a"]}"#);
        assert_eq!(found, Vec::<String>::new());
    }

    #[test]
    fn a_repeated_name_with_a_newline_is_escaped() {
        let found = super::repeated(b"{\"a\\nb\":1,\"a\\nb\":2}");
        assert_eq!(
            found,
            ["$.a\\nb is repeated; a member name may appear once per object"]
        );
    }
}
