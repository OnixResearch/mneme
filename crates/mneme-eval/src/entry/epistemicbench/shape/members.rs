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
//! all, or nesting deeper than [`MAX_DEPTH`]. A value is the root or one
//! child of a container (an array item or an object member's value, never
//! its name), each counted once whether it is a scalar or a container,
//! empty or not. It also refuses a string, member name or value, whose
//! decoded UTF-8 text is longer than [`super::MAX_TEXT_BYTES`]: the length
//! is counted from the raw bytes, each escape as the bytes it decodes to,
//! before any string is decoded or owned. Malformed JSON is left to the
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

/// The walk's state: the open containers, how many values have begun, and
/// whether the next token that can begin a value begins one.
struct Walk {
    stack: Vec<Open>,
    values: usize,
    expects_value: bool,
}

impl Walk {
    /// Whether the next string names a member of the innermost object.
    fn expects_name(&self) -> bool {
        matches!(
            self.stack.last(),
            Some(Open::Object {
                expects_name: true,
                ..
            })
        )
    }

    /// A token that can begin a value: count the value it begins, if one
    /// was expected; `false` once more than [`super::MAX_VALUES`] began.
    fn begin(&mut self, diagnostics: &mut super::Diagnostics) -> bool {
        if !self.expects_value {
            return true;
        }
        self.expects_value = false;
        self.values = self.values.saturating_add(1);
        if self.values > super::MAX_VALUES {
            diagnostics.push(format_args!(
                "the report holds more than {} values",
                super::MAX_VALUES
            ));
            return false;
        }
        true
    }
}

/// Report every repeated member name in `bytes` into `diagnostics`, each
/// named by the path of its object, and refuse an impossible cardinality;
/// nothing is reported when every object names each member once and every
/// container is within its bounds.
pub(super) fn repeated(bytes: &[u8], diagnostics: &mut super::Diagnostics) {
    walk(bytes, diagnostics);
}

/// Walk `bytes` once, reporting into `diagnostics`; the walk where it
/// stopped.
fn walk(bytes: &[u8], diagnostics: &mut super::Diagnostics) -> Walk {
    let mut walk = Walk {
        stack: Vec::with_capacity(16),
        values: 0,
        expects_value: true,
    };
    let mut cursor = 0_usize;
    for _step in 0..bytes.len() {
        let Some(&byte) = bytes.get(cursor) else {
            break;
        };
        let Step::Next(next) = step(bytes, (cursor, byte), (&mut walk, &mut *diagnostics)) else {
            break;
        };
        cursor = next;
    }
    debug_assert!(
        walk.stack.len() <= MAX_DEPTH,
        "the walk stayed within its depth"
    );
    debug_assert!(walk.values <= bytes.len(), "a value takes a byte");
    walk
}

/// The walk's effect of the byte at `cursor`.
fn step(
    bytes: &[u8],
    (cursor, byte): (usize, u8),
    (walk, diagnostics): (&mut Walk, &mut super::Diagnostics),
) -> Step {
    debug_assert!(cursor < bytes.len(), "the byte is in the input");
    debug_assert!(
        walk.stack.len() <= MAX_DEPTH,
        "the walk stayed within its depth"
    );
    let next = cursor.saturating_add(1);
    match byte {
        b' ' | b'\t' | b'\n' | b'\r' => Step::Next(next),
        b'"' if walk.expects_name() => member_name(bytes, cursor, (&mut walk.stack, diagnostics)),
        b'"' => {
            if !walk.begin(diagnostics) {
                return Step::Stop;
            }
            string_value(bytes, cursor, (&walk.stack, diagnostics))
        }
        b'{' | b'[' => container(byte, next, (walk, diagnostics)),
        b'}' | b']' => {
            walk.stack.pop();
            walk.expects_value = false;
            Step::Next(next)
        }
        b',' => {
            walk.expects_value = matches!(walk.stack.last(), Some(Open::Array { .. }));
            match separate(&mut walk.stack) {
                Some(crowded) => {
                    diagnostics.push(format_args!("{} {crowded}", path(&walk.stack, None)));
                    Step::Stop
                }
                None => Step::Next(next),
            }
        }
        b':' => {
            assign(&mut walk.stack);
            walk.expects_value = true;
            Step::Next(next)
        }
        _ if walk.begin(diagnostics) => Step::Next(next),
        _ => Step::Stop,
    }
}

/// A `{` or `[` at the byte before `next`: it begins a value, and the
/// container it opens is entered unless it nests too deep.
fn container(
    byte: u8,
    next: usize,
    (walk, diagnostics): (&mut Walk, &mut super::Diagnostics),
) -> Step {
    if !walk.begin(diagnostics) {
        return Step::Stop;
    }
    if walk.stack.len() >= MAX_DEPTH {
        diagnostics.push(format_args!(
            "the report nests deeper than {MAX_DEPTH} levels"
        ));
        return Step::Stop;
    }
    walk.stack.push(open(byte));
    // An array's first item may follow; an object's first token is a name.
    walk.expects_value = byte == b'[';
    debug_assert!(
        matches!(byte, b'{' | b'['),
        "only a bracket opens a container"
    );
    Step::Next(next)
}

/// A string naming a member of the innermost object, its opening quote at
/// `start`: refused when its decoded text is too long, before it is decoded;
/// otherwise recorded, and refused when the object already names it.
fn member_name(
    bytes: &[u8],
    start: usize,
    (stack, diagnostics): (&mut [Open], &mut super::Diagnostics),
) -> Step {
    debug_assert_eq!(bytes.get(start), Some(&b'"'), "a name starts at its quote");
    let Some(end) = bounded_string_end(bytes, start) else {
        diagnostics.push(format_args!(
            "{} names a member longer than {} bytes",
            path(stack, None),
            super::MAX_TEXT_BYTES
        ));
        return Step::Stop;
    };
    debug_assert!(end > start, "a name spans at least its opening quote");
    let repeated = bytes.get(start..end).and_then(|lexeme| name(stack, lexeme));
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

/// A string value, its opening quote at `start`: refused when its decoded
/// text is too long, and never decoded.
fn string_value(
    bytes: &[u8],
    start: usize,
    (stack, diagnostics): (&[Open], &mut super::Diagnostics),
) -> Step {
    if let Some(end) = bounded_string_end(bytes, start) {
        return Step::Next(end);
    }
    let member = if let Some(Open::Object { member, .. }) = stack.last() {
        member.as_deref()
    } else {
        None
    };
    diagnostics.push(format_args!(
        "{} holds a string longer than {} bytes",
        path(stack, member),
        super::MAX_TEXT_BYTES
    ));
    Step::Stop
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

/// The offset just past the string whose opening quote is at `start` (the
/// end of the bytes when it is not closed), or `None` once its decoded UTF-8
/// text holds more than [`super::MAX_TEXT_BYTES`] bytes. Raw bytes decode to
/// themselves and each escape to the bytes it stands for, so nothing is
/// decoded to measure it.
fn bounded_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut cursor = start.saturating_add(1);
    let mut total_bytes = 0_usize;
    for _step in 0..bytes.len() {
        let (decoded_bytes, next) = match bytes.get(cursor) {
            None => return Some(bytes.len()),
            Some(b'"') => return Some(cursor.saturating_add(1)),
            Some(b'\\') => escape(bytes, cursor),
            Some(_other) => (1, cursor.saturating_add(1)),
        };
        total_bytes = total_bytes.saturating_add(decoded_bytes);
        if total_bytes > super::MAX_TEXT_BYTES {
            return None;
        }
        cursor = next;
    }
    Some(bytes.len())
}

/// The decoded UTF-8 length of the escape whose backslash is at `cursor`,
/// and the offset just past it. `\uXXXX` decodes to the UTF-8 length of its
/// code unit, and a high and a low surrogate escape together to the four
/// bytes of their character; every other escape decodes to one byte. A
/// malformed escape is measured as one byte and left to the parser.
fn escape(bytes: &[u8], cursor: usize) -> (usize, usize) {
    debug_assert_eq!(
        bytes.get(cursor),
        Some(&b'\\'),
        "an escape starts at its backslash"
    );
    debug_assert!(cursor < bytes.len(), "the escape is in the input");
    let after = |offset: usize| cursor.saturating_add(offset);
    if bytes.get(after(1)) != Some(&b'u') {
        return (1, after(2));
    }
    let Some(unit) = code_unit(bytes, after(2)) else {
        return (1, after(2));
    };
    let is_high = (0xD800..0xDC00).contains(&unit);
    let is_pair = is_high
        && bytes.get(after(6)..after(8)) == Some(b"\\u".as_slice())
        && code_unit(bytes, after(8)).is_some_and(|low| (0xDC00..0xE000).contains(&low));
    if is_pair {
        return (4, after(12));
    }
    let utf8_bytes = if unit < 0x80 {
        1
    } else if unit < 0x800 {
        2
    } else {
        3
    };
    (utf8_bytes, after(6))
}

/// The four hexadecimal digits at `at` as one UTF-16 code unit.
fn code_unit(bytes: &[u8], at: usize) -> Option<u32> {
    let digits = bytes.get(at..at.saturating_add(4))?;
    if !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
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

    /// The JSON values the walk counted in `bytes`.
    fn values(bytes: &[u8]) -> usize {
        super::walk(bytes, &mut super::super::Diagnostics::new()).values
    }

    #[test]
    fn each_value_is_counted_once_and_member_names_are_not_values() {
        for (json, count) in [
            ("0", 1),
            ("[0]", 2),
            ("[[],[]]", 3),
            ("[ [ ] , { } ]", 3),
            ("{}", 1),
            (r#"{"a":1}"#, 2),
            (r#"{"a":"b","c":[true,null,-1.5e3]}"#, 6),
            (r#"["a\"b",{"k":{}}]"#, 4),
        ] {
            assert_eq!(values(json.as_bytes()), count, "{json}");
        }
    }

    /// A JSON tree of exactly `total` values (`total` above 1,089) whose
    /// leaves are `leaf`: a root array of 64 arrays, each of 16 arrays,
    /// holding the leaves 64 at a time.
    fn tree(total: usize, leaf: &str) -> String {
        // The root, its 64 arrays and their 1,024 arrays.
        let mut leaves = total.saturating_sub(1_089);
        let groups: Vec<String> = (0..1_024)
            .map(|_group| {
                let count = leaves.min(64);
                leaves = leaves.saturating_sub(count);
                format!("[{}]", vec![leaf; count].join(","))
            })
            .collect();
        assert_eq!(leaves, 0, "every leaf was placed");
        let middles: Vec<String> = groups
            .chunks(16)
            .map(|chunk| format!("[{}]", chunk.join(",")))
            .collect();
        format!("[{}]", middles.join(","))
    }

    #[test]
    fn the_value_cap_holds_on_both_sides_for_scalar_and_empty_leaves() {
        let cap = super::super::MAX_VALUES;
        for leaf in ["0", "[]", "{}", "\"\""] {
            let at_cap = tree(cap, leaf);
            assert_eq!(values(at_cap.as_bytes()), cap, "{leaf}");
            assert_eq!(walked(at_cap.as_bytes()), Vec::<String>::new(), "{leaf}");
            let over = tree(cap.saturating_add(1), leaf);
            assert_eq!(
                walked(over.as_bytes()),
                ["the report holds more than 65536 values"],
                "{leaf}"
            );
        }
    }

    /// `text` as a member name and as a member value, each in its own
    /// object.
    fn as_name_and_value(text: &str) -> [String; 2] {
        [format!("{{\"{text}\":0}}"), format!("{{\"k\":\"{text}\"}}")]
    }

    #[test]
    fn a_string_is_bounded_by_its_decoded_bytes_before_it_is_owned() -> serde_json::Result<()> {
        let limit_bytes = super::super::MAX_TEXT_BYTES;
        let pad = |decoded: usize| "a".repeat(limit_bytes.saturating_sub(decoded));
        // Each spelling decodes to the bytes named with it.
        for (spelling, decoded) in [
            ("a", 1),
            ("\\u0041", 1),
            ("\\\"", 1),
            ("\\n", 1),
            ("é", 2),
            ("\\u00e9", 2),
            ("\\u20ac", 3),
            ("\\ud83d\\ude00", 4),
        ] {
            let exact = format!("{}{spelling}", pad(decoded));
            let over = format!("{}{spelling}", pad(decoded.saturating_sub(1)));
            let text: String = serde_json::from_str(&format!("\"{exact}\""))?;
            assert_eq!(text.len(), limit_bytes, "{spelling}");
            for (json, kind) in as_name_and_value(&exact).iter().zip(["name", "value"]) {
                assert_eq!(
                    walked(json.as_bytes()),
                    Vec::<String>::new(),
                    "{kind} {spelling}"
                );
            }
            let [name, value] = as_name_and_value(&over);
            assert_eq!(
                walked(name.as_bytes()),
                ["$ names a member longer than 4096 bytes"],
                "{spelling}"
            );
            assert_eq!(
                walked(value.as_bytes()),
                ["$.k holds a string longer than 4096 bytes"],
                "{spelling}"
            );
        }
        Ok(())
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
