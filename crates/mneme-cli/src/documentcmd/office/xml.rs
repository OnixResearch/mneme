//! Strict bounded pure-Rust XML event parser for Office Open XML parts.

const MAX_XML_DEPTH: usize = 256;
const MAX_XML_EVENTS: usize = 500_000;
const MAX_ATTRS_PER_TAG: usize = 128;

/// One well-formed XML event emitted in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Event {
    Start {
        local: String,
        attrs: Vec<(String, String)>,
    },
    End {
        local: String,
    },
    Text(String),
}

/// Extract the local name after an optional XML namespace prefix (`w:p` -> `p`).
pub(super) fn local_name(qualified: &str) -> &str {
    qualified
        .split_once(':')
        .map_or(qualified, |(_, local)| local)
}

/// Find the first attribute matching `key` either exactly or by local name.
pub(super) fn find_attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(name, _)| name == key || local_name(name) == key)
        .map(|(_, value)| value.as_str())
}

/// Parse one UTF-8 XML part into a bounded, validated sequence of events.
///
/// Fails closed on invalid UTF-8, `<!DOCTYPE` / `<!ENTITY` declarations,
/// malformed tags, mismatched end tags, excessive depth, or unclosed elements.
pub(super) fn parse(bytes: &[u8]) -> Result<Vec<Event>, String> {
    let raw = std::str::from_utf8(bytes).map_err(|_| "XML part is not valid UTF-8".to_owned())?;
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut parser = Parser {
        src: text,
        pos: 0,
        stack: Vec::new(),
        events: Vec::new(),
    };
    parser.run()?;
    Ok(parser.events)
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    stack: Vec<String>,
    events: Vec<Event>,
}

impl<'a> Parser<'a> {
    fn remaining(&self) -> &'a str {
        self.src.get(self.pos..).unwrap_or("")
    }

    fn push_event(&mut self, event: Event) -> Result<(), String> {
        if self.events.len() >= MAX_XML_EVENTS {
            return Err(format!(
                "XML part exceeds maximum of {MAX_XML_EVENTS} events"
            ));
        }
        self.events.push(event);
        Ok(())
    }

    fn run(&mut self) -> Result<(), String> {
        while self.pos < self.src.len() {
            let rem = self.remaining();
            if rem.starts_with('<') {
                self.parse_markup()?;
            } else {
                let next_lt = rem.find('<').unwrap_or(rem.len());
                let raw_text = &rem[..next_lt];
                self.pos = self.pos.saturating_add(next_lt);
                if !raw_text.is_empty() {
                    let decoded = unescape_xml(raw_text)?;
                    self.push_event(Event::Text(decoded))?;
                }
            }
        }
        if let Some(unclosed) = self.stack.last() {
            return Err(format!("malformed XML: unclosed element <{unclosed}>"));
        }
        Ok(())
    }

    fn parse_markup(&mut self) -> Result<(), String> {
        let rem = self.remaining();
        if rem.starts_with("<!--") {
            return self.skip_until("-->", "unterminated XML comment");
        }
        if rem.starts_with("<?") {
            return self.skip_until("?>", "unterminated XML processing instruction");
        }
        if rem.starts_with("<![CDATA[") {
            return self.parse_cdata();
        }
        if rem.starts_with("<!") {
            return Err(
                "disallowed XML declaration (DOCTYPE/ENTITY forbidden in OOXML)".to_owned(),
            );
        }
        if rem.starts_with("</") {
            return self.parse_end_tag();
        }
        self.parse_start_tag()
    }

    fn skip_until(&mut self, needle: &str, message: &str) -> Result<(), String> {
        let rem = self.remaining();
        let Some(idx) = rem.find(needle) else {
            return Err(format!("malformed XML: {message}"));
        };
        self.pos = self.pos.saturating_add(idx).saturating_add(needle.len());
        Ok(())
    }

    fn parse_cdata(&mut self) -> Result<(), String> {
        let prefix_len = "<![CDATA[".len();
        let rem = self
            .remaining()
            .get(prefix_len..)
            .ok_or_else(|| "malformed XML: truncated CDATA".to_owned())?;
        let Some(end_idx) = rem.find("]]>") else {
            return Err("malformed XML: unterminated CDATA section".to_owned());
        };
        let content = rem[..end_idx].to_owned();
        self.pos = self
            .pos
            .saturating_add(prefix_len)
            .saturating_add(end_idx)
            .saturating_add(3);
        if !content.is_empty() {
            self.push_event(Event::Text(content))?;
        }
        Ok(())
    }

    fn parse_end_tag(&mut self) -> Result<(), String> {
        self.pos = self.pos.saturating_add(2); // skip "</"
        self.skip_ws();
        let name = self.read_name()?;
        self.skip_ws();
        if !self.remaining().starts_with('>') {
            return Err(format!("malformed XML: expected '>' closing </{name}>"));
        }
        self.pos = self.pos.saturating_add(1);
        let Some(opened) = self.stack.pop() else {
            return Err(format!("malformed XML: unexpected closing tag </{name}>"));
        };
        if opened != name {
            return Err(format!(
                "malformed XML: mismatched closing tag </{name}> for <{opened}>"
            ));
        }
        self.push_event(Event::End {
            local: local_name(&name).to_owned(),
        })
    }

    fn parse_start_tag(&mut self) -> Result<(), String> {
        self.pos = self.pos.saturating_add(1); // skip '<'
        let name = self.read_name()?;
        let mut attrs = Vec::new();
        let is_self_closing = loop {
            self.skip_ws();
            let rem = self.remaining();
            if rem.starts_with("/>") {
                self.pos = self.pos.saturating_add(2);
                break true;
            }
            if rem.starts_with('>') {
                self.pos = self.pos.saturating_add(1);
                break false;
            }
            if rem.is_empty() {
                return Err(format!("malformed XML: unterminated start tag <{name}>"));
            }
            if attrs.len() >= MAX_ATTRS_PER_TAG {
                return Err(format!(
                    "malformed XML: element <{name}> exceeds {MAX_ATTRS_PER_TAG} attributes"
                ));
            }
            let attr_name = self.read_name()?;
            self.skip_ws();
            if !self.remaining().starts_with('=') {
                return Err(format!(
                    "malformed XML: expected '=' after attribute {attr_name:?}"
                ));
            }
            self.pos = self.pos.saturating_add(1);
            self.skip_ws();
            let attr_value = self.read_quoted_value()?;
            attrs.push((attr_name, attr_value));
        };

        let local = local_name(&name).to_owned();
        if !is_self_closing {
            if self.stack.len() >= MAX_XML_DEPTH {
                return Err(format!(
                    "malformed XML: nesting depth exceeds maximum of {MAX_XML_DEPTH}"
                ));
            }
            self.stack.push(name);
        }
        self.push_event(Event::Start {
            local: local.clone(),
            attrs,
        })?;
        if is_self_closing {
            self.push_event(Event::End { local })?;
        }
        Ok(())
    }

    fn skip_ws(&mut self) {
        let rem = self.remaining();
        let count = rem
            .bytes()
            .take_while(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
            .count();
        self.pos = self.pos.saturating_add(count);
    }

    fn read_name(&mut self) -> Result<String, String> {
        let rem = self.remaining();
        let mut end = 0;
        for (idx, ch) in rem.char_indices() {
            let valid = if idx == 0 {
                ch.is_alphabetic() || ch == '_' || ch == ':'
            } else {
                ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':')
            };
            if valid {
                end = idx.saturating_add(ch.len_utf8());
            } else {
                break;
            }
        }
        if end == 0 {
            return Err("malformed XML: expected element or attribute name".to_owned());
        }
        let name = rem[..end].to_owned();
        self.pos = self.pos.saturating_add(end);
        Ok(name)
    }

    fn read_quoted_value(&mut self) -> Result<String, String> {
        let rem = self.remaining();
        let quote = match rem.as_bytes().first().copied() {
            Some(b'"') => '"',
            Some(b'\'') => '\'',
            _ => return Err("malformed XML: expected quoted attribute value".to_owned()),
        };
        let rest = &rem[1..];
        let Some(end_idx) = rest.find(quote) else {
            return Err("malformed XML: unterminated attribute value".to_owned());
        };
        let raw = &rest[..end_idx];
        self.pos = self.pos.saturating_add(end_idx).saturating_add(2);
        unescape_xml(raw)
    }
}

fn unescape_xml(input: &str) -> Result<String, String> {
    if !input.contains('&') {
        return Ok(input.to_owned());
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx.saturating_add(1)..];
        let Some(semi_idx) = after_amp.find(';') else {
            return Err("malformed XML: unterminated entity reference".to_owned());
        };
        let entity = &after_amp[..semi_idx];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            numeric if numeric.starts_with('#') => {
                out.push(decode_numeric_entity(&numeric[1..])?);
            }
            other => {
                return Err(format!("unsupported XML entity reference &{other};"));
            }
        }
        rest = &after_amp[semi_idx.saturating_add(1)..];
    }
    out.push_str(rest);
    Ok(out)
}

fn decode_numeric_entity(spec: &str) -> Result<char, String> {
    let code = if let Some(hex) = spec.strip_prefix('x').or_else(|| spec.strip_prefix('X')) {
        u32::from_str_radix(hex, 16)
            .map_err(|_| format!("malformed hex character reference &#{spec};"))?
    } else {
        spec.parse::<u32>()
            .map_err(|_| format!("malformed decimal character reference &#{spec};"))?
    };
    if code == 0 {
        return Err("disallowed NUL character reference in XML".to_owned());
    }
    char::from_u32(code).ok_or_else(|| format!("invalid Unicode scalar &#{spec};"))
}
