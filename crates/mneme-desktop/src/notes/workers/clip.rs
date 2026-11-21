//! The explicit web fetch and reusable HTML-to-note import path.

const SETTINGS_FILE: &str = "web-clipper.json";
const SETTINGS_LIMIT: usize = 64 * 1_024;
const URL_LIMIT: usize = 8 * 1_024;
const HTML_LIMIT: usize = 512 * 1_024;
const FETCH_TIMEOUT_MS: u64 = 30_000;
const REQUEST_LIMIT: usize = 16 * 1_024;

/// The operator-owned fetcher command stored in `web-clipper.json`.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    executable: std::path::PathBuf,
    args: Vec<String>,
}

impl Settings {
    /// Read an optional fetcher configuration from the Mneme configuration directory.
    pub fn read(directory: &std::path::Path) -> Result<Option<Settings>, String> {
        let path = directory.join(SETTINGS_FILE);
        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
        };
        let mut bytes = Vec::new();
        let mut reader = std::io::Read::take(file, SETTINGS_LIMIT as u64 + 1);
        std::io::Read::read_to_end(&mut reader, &mut bytes)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        if bytes.len() > SETTINGS_LIMIT {
            return Err("web clipper settings exceed the 64 KiB limit".to_owned());
        }
        let settings: Settings = serde_json::from_slice(&bytes)
            .map_err(|error| format!("invalid {}: {error}", path.display()))?;
        Ok(Some(settings))
    }

    fn invocation(&self) -> Result<mneme_recall::inference::InvocationConfig, String> {
        let worker = mneme_recall::inference::WorkerCommand {
            executable: self.executable.clone(),
            args: self.args.iter().map(std::ffi::OsString::from).collect(),
        };
        let digest = mneme_recall::inference::input_digest(b"mneme.web-clipper.v1");
        let config = mneme_recall::inference::InvocationConfig {
            descriptor: mneme_recall::inference::ModelDescriptor {
                adapter_id: "operator-web-fetcher".to_owned(),
                adapter_version: "1".to_owned(),
                model_id: "web-page".to_owned(),
                model_revision: "bounded-json-v1".to_owned(),
                artifact_digest: digest.clone(),
                tokenizer_id: "none".to_owned(),
                tokenizer_digest: digest.clone(),
                prompt_template_digest: digest.clone(),
                output_schema_digest: digest.clone(),
                settings_digest: digest,
            },
            worker,
        };
        let limits = limits();
        mneme_recall::inference::validate_invocation(&config, limits)?;
        Ok(config)
    }
}

/// The validated page returned by the configured fetcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub final_url: String,
    pub html: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FetchResponse {
    status: u16,
    final_url: String,
    content_type: String,
    body: String,
}

/// Invoke one configured worker with the URL and fixed fetch bounds on stdin.
///
/// The invocation owns its control, so it runs to completion or its deadline.
pub fn fetch(settings: &Settings, url: &str) -> Result<Page, String> {
    fetch_with(settings, url, &mneme_recall::inference::InvocationControl::new())
}

/// Invoke the configured fetcher, stopping its worker when `control` is
/// cancelled.
///
/// Cancellation reaches the host supervisor, which kills and reaps the worker
/// before returning a cancelled outcome; no page is parsed from a stopped
/// fetch.
pub fn fetch_with(
    settings: &Settings,
    url: &str,
    control: &mneme_recall::inference::InvocationControl,
) -> Result<Page, String> {
    if url.len() > URL_LIMIT {
        return Err("URL exceeds the 8 KiB clip limit".to_owned());
    }
    if !mneme_notes::linking::web::is_http_url(url) {
        return Err("enter an absolute HTTP or HTTPS URL".to_owned());
    }
    let invocation = settings.invocation()?;
    let request = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "url": url,
        "maxBytes": HTML_LIMIT,
        "timeoutMs": FETCH_TIMEOUT_MS,
    }))
    .map_err(|error| format!("cannot encode web fetch request: {error}"))?;
    if request.len() > REQUEST_LIMIT {
        return Err("web fetch request exceeds the 16 KiB invocation limit".to_owned());
    }
    let outcome = mneme_recall::inference::invoke_json(
        &invocation,
        request,
        limits(),
        control,
    );
    match outcome.status {
        mneme_recall::inference::InvocationStatus::Complete => {
            let bytes = outcome
                .output
                .ok_or_else(|| "web fetcher returned no JSON response".to_owned())?;
            let response: FetchResponse = serde_json::from_slice(&bytes)
                .map_err(|error| format!("web fetcher response is not valid JSON: {error}"))?;
            validate_response(response)
        }
        mneme_recall::inference::InvocationStatus::Timeout => {
            Err("web fetcher exceeded the 30-second time limit".to_owned())
        }
        mneme_recall::inference::InvocationStatus::Cancelled => {
            Err("web fetch was cancelled".to_owned())
        }
        mneme_recall::inference::InvocationStatus::Unavailable => {
            Err("configured web fetcher is unavailable".to_owned())
        }
        mneme_recall::inference::InvocationStatus::Failed => {
            Err("configured web fetcher failed before returning a response".to_owned())
        }
        mneme_recall::inference::InvocationStatus::Oversized => {
            Err("web fetcher response exceeded the 4 MiB worker output limit".to_owned())
        }
        mneme_recall::inference::InvocationStatus::Malformed => {
            Err("web fetcher did not return bounded JSON".to_owned())
        }
    }
}

fn limits() -> mneme_recall::inference::InvocationLimits {
    mneme_recall::inference::InvocationLimits {
        max_input_bytes: REQUEST_LIMIT,
        max_output_bytes: mneme_recall::inference::MAX_INVOCATION_OUTPUT_BYTES,
        max_wall_time: std::time::Duration::from_millis(FETCH_TIMEOUT_MS),
    }
}

fn validate_response(response: FetchResponse) -> Result<Page, String> {
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "page fetch returned HTTP status {}",
            response.status
        ));
    }
    if response.final_url.len() > URL_LIMIT
        || !mneme_notes::linking::web::is_http_url(&response.final_url)
    {
        return Err("fetcher returned an invalid final HTTP or HTTPS URL".to_owned());
    }
    let media_type = response
        .content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    if !media_type.eq_ignore_ascii_case("text/html")
        && !media_type.eq_ignore_ascii_case("application/xhtml+xml")
    {
        return Err(format!(
            "refusing non-HTML response with content type {:?}",
            response.content_type
        ));
    }
    if response.body.len() > HTML_LIMIT {
        return Err(format!(
            "HTML body exceeds the 512 KiB ({HTML_LIMIT}-byte) clip limit"
        ));
    }
    Ok(Page {
        final_url: response.final_url,
        html: response.body,
    })
}

/// A reusable, side-effect-free HTML import result for one captured page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedSource {
    pub title: String,
    pub source: String,
    pub final_url: String,
    pub captured: String,
}

/// Convert HTML and its final page URL into a Markdown source with properties.
pub fn import_html(html: &str, final_url: &str, captured: &str) -> Result<ImportedSource, String> {
    if !is_rfc3339(captured) {
        return Err("capture time must be a bounded RFC 3339 timestamp".to_owned());
    }
    let article = mneme_notes::linking::web::extract(html, final_url)?;
    let source = format!(
        "---\nsource: \"{}\"\ncaptured: \"{}\"\n---\n\n{}\n",
        final_url, captured, article.markdown
    );
    Ok(ImportedSource {
        title: article.title,
        source,
        final_url: final_url.to_owned(),
        captured: captured.to_owned(),
    })
}

fn is_rfc3339(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !(20..=64).contains(&bytes.len())
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(bytes[10], b'T' | b't')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return false;
    }
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        number(&bytes[..4]),
        number(&bytes[5..7]),
        number(&bytes[8..10]),
        number(&bytes[11..13]),
        number(&bytes[14..16]),
        number(&bytes[17..19]),
    ) else {
        return false;
    };
    let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap => 29,
        2 => 28,
        _ => 0,
    };
    if day == 0 || day > month_days || hour > 23 || minute > 59 || second > 60 {
        return false;
    }
    let mut index = 19;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if start == index {
            return false;
        }
    }
    if bytes
        .get(index)
        .is_some_and(|byte| matches!(*byte, b'Z' | b'z'))
        && index + 1 == bytes.len()
    {
        return true;
    }
    if !bytes
        .get(index)
        .is_some_and(|byte| matches!(*byte, b'+' | b'-'))
    {
        return false;
    }
    let offset_hour = number(bytes.get(index + 1..index + 3).unwrap_or_default());
    let offset_minute = number(bytes.get(index + 4..index + 6).unwrap_or_default());
    bytes.get(index + 3) == Some(&b':')
        && index + 6 == bytes.len()
        && offset_hour.is_some_and(|hour| hour <= 23)
        && offset_minute.is_some_and(|minute| minute <= 59)
}

fn number(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0_u32, |number, byte| {
        if byte.is_ascii_digit() {
            number.checked_mul(10)?.checked_add(u32::from(*byte - b'0'))
        } else {
            None
        }
    })
}

/// Capture the current time as an RFC 3339 string for front matter.
#[allow(unknown_lints, ambient_clock)] // the explicitly requested capture time is part of the note
pub fn captured_now() -> Result<String, String> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "system clock is before the Unix epoch".to_owned())?;
    let nanos = i64::try_from(duration.as_nanos())
        .map_err(|_| "system clock is outside the supported timestamp range".to_owned())?;
    Ok(mneme_core::Timestamp::from_nanos(nanos).to_rfc3339())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_path_keeps_metadata_and_readable_markup() {
        let result = import_html(
            "<html><head><title>Story</title></head><body><article><h1>Heading</h1><p><a href='/source'>Link</a> <img src='/image.png' alt='Image'></p></article></body></html>",
            "https://example.test/story",
            "2026-11-15T12:00:00Z",
        )
        .expect("clip source");
        assert_eq!(result.title, "Story");
        assert!(
            result
                .source
                .contains("source: \"https://example.test/story\"")
        );
        assert!(result.source.contains("captured: \"2026-11-15T12:00:00Z\""));
        assert!(result.source.contains("# Heading"));
        assert!(
            result
                .source
                .contains("[Link](https://example.test/source)")
        );
        assert!(
            result
                .source
                .contains("[Image](https://example.test/image.png)")
        );
    }

    #[test]
    fn rejects_invalid_capture_times() {
        assert!(is_rfc3339("2026-11-15T12:00:00Z"));
        assert!(is_rfc3339("2026-11-15T12:00:00.123+03:30"));
        assert!(!is_rfc3339("2026-02-30T12:00:00Z"));
        assert!(!is_rfc3339("2026-11-15T12:00:00"));
    }
}
