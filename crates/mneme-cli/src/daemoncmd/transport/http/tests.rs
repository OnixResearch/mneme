//! Request-head limits and header syntax, independent of how bytes arrive.

/// A request whose head, blank line included, is exactly `total` bytes,
/// followed by two body bytes.
fn request_of(total: usize) -> Vec<u8> {
    let prefix = b"GET /health HTTP/1.1\r\nX-Pad: ";
    let padding = total - prefix.len() - super::HEAD_END.len();
    [
        prefix.as_slice(),
        &vec![b'a'; padding],
        super::HEAD_END,
        b"{}",
    ]
    .concat()
}

/// The outcome when every byte arrives in one read.
fn whole(bytes: &[u8]) -> Result<Option<usize>, u16> {
    super::head_end(bytes, 0).map_err(|refusal| refusal.status)
}

/// The outcome when the bytes arrive one per read.
fn trickled(bytes: &[u8]) -> Result<Option<usize>, u16> {
    let mut received = Vec::with_capacity(bytes.len());
    let mut scanned = 0;
    for byte in bytes {
        received.push(*byte);
        match super::head_end(&received, scanned) {
            Ok(Some(end)) => return Ok(Some(end)),
            Ok(None) => scanned = received.len(),
            Err(refusal) => return Err(refusal.status),
        }
    }
    Ok(None)
}

#[test]
fn a_head_ending_exactly_at_the_limit_is_accepted_however_it_arrives() {
    let request = request_of(super::MAX_HEADER_BYTES);
    let end = Some(super::MAX_HEADER_BYTES - super::HEAD_END.len());
    assert_eq!(whole(&request), Ok(end));
    assert_eq!(trickled(&request), Ok(end));
}

#[test]
fn a_head_one_byte_over_the_limit_is_refused_however_it_arrives() {
    let request = request_of(super::MAX_HEADER_BYTES + 1);
    assert_eq!(whole(&request), Err(431));
    assert_eq!(trickled(&request), Err(431));
}

fn field(line: &str) -> Result<(String, String), u16> {
    super::header_field(line).map_err(|refusal| refusal.status)
}

#[test]
fn header_names_are_tokens_and_only_optional_whitespace_is_trimmed() {
    let parsed = field("Host: \t127.0.0.1:8080 \t");
    assert_eq!(parsed, Ok(("host".to_owned(), "127.0.0.1:8080".to_owned())));
    assert_eq!(field("Host : 127.0.0.1:8080"), Err(400));
    assert_eq!(field(" Host: 127.0.0.1:8080"), Err(400));
    assert_eq!(field("Host:\u{b}127.0.0.1:8080"), Err(400));
    assert_eq!(field(": 127.0.0.1:8080"), Err(400));
    let unicode = field("Host: 127.0.0.1:8080\u{a0}");
    assert_eq!(
        unicode,
        Ok(("host".to_owned(), "127.0.0.1:8080\u{a0}".to_owned()))
    );
}

#[test]
fn only_the_complete_json_media_type_is_json() {
    assert!(super::json_media_type("application/json"));
    assert!(super::json_media_type("Application/JSON; charset=utf-8"));
    assert!(super::json_media_type(
        " \tapplication/json\t ;charset=utf-8"
    ));
    assert!(!super::json_media_type("application/jsonx"));
    assert!(!super::json_media_type("application/json-seq"));
    assert!(!super::json_media_type("application/json+x; charset=utf-8"));
    assert!(!super::json_media_type("text/plain; application/json"));
}
