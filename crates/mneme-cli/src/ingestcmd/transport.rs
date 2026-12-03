//! Bounded, mockable HTTP transport for explicit `mneme ingest` commands.

/// Maximum metadata response size (4 MiB).
pub(crate) const MAX_METADATA_BYTES: usize = 4 * 1024 * 1024;
/// Maximum retained PDF size (256 MiB, matching `mneme pages`).
pub(crate) const MAX_PDF_BYTES: usize = 256 * 1024 * 1024;

// The per-request byte limit follows the fixed curl options.
const CURL_REQUEST_FLAGS: [&str; 7] = [
    "--fail-with-body",
    "--silent",
    "--show-error",
    "--location",
    "--max-time",
    "30",
    "--max-filesize",
];

/// Resource, accepted media type, and response budget for one fetch.
pub(crate) struct GetRequest<'a> {
    pub(crate) url: &'a str,
    pub(crate) accept: &'a str,
    pub(crate) max_bytes: usize,
}

/// Synchronous HTTP GET transport abstraction so all unit tests run offline.
pub(crate) trait HttpTransport {
    fn get(&self, request: GetRequest<'_>) -> Result<Vec<u8>, String>;
}

/// Production HTTP transport backed by `curl` (HTTPS/HTTP with redirects and timeouts).
pub(crate) struct Curl;

impl HttpTransport for Curl {
    fn get(&self, request: GetRequest<'_>) -> Result<Vec<u8>, String> {
        require_http_url(request.url)?;
        let output = curl_output(&request)?;
        curl_stdout(request.url, output, request.max_bytes)
    }
}

/// Require an explicit HTTP(S) scheme before handing the URL to `curl`.
fn require_http_url(url: &str) -> Result<(), String> {
    if is_http_url(url) {
        return Ok(());
    }
    Err(format!("refusing non-HTTP(S) URL: {url}"))
}

fn is_http_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Invoke `curl` with bounded time, redirects, and response size.
fn curl_output(request: &GetRequest<'_>) -> Result<std::process::Output, String> {
    curl_command(request)
        .output()
        .map_err(|error| format!("failed to invoke curl for {}: {error}", request.url))
}

fn curl_command(request: &GetRequest<'_>) -> std::process::Command {
    let mut command = std::process::Command::new("curl");
    command
        .args(CURL_REQUEST_FLAGS)
        .arg(request.max_bytes.to_string());
    command.arg("-H").arg(format!("Accept: {}", request.accept));
    command.args([
        "-H",
        "User-Agent: mneme-cli/0.1 (bibliographic-ingest)",
        "--",
        request.url,
    ]);
    command
}

/// Reject a failed `curl` exit or a response over the byte budget.
fn curl_stdout(
    url: &str,
    output: std::process::Output,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    if !output.status.success() {
        return Err(curl_failure(url, &output));
    }
    if output.stdout.len() > max_bytes {
        return Err(format!(
            "response from {url} exceeded {max_bytes} byte limit ({} bytes)",
            output.stdout.len()
        ));
    }
    debug_assert!(
        output.stdout.len() <= max_bytes,
        "an accepted curl response stays inside its byte budget"
    );
    Ok(output.stdout)
}

/// Explain a failed `curl` exit, including its stderr detail when present.
fn curl_failure(url: &str, output: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let detail = stderr.trim();
    if detail.is_empty() {
        format!("HTTP fetch failed for {url} (status {})", output.status)
    } else {
        format!("HTTP fetch failed for {url}: {detail}")
    }
}

#[cfg(test)]
pub(crate) struct Mock {
    responses: std::collections::BTreeMap<String, Result<Vec<u8>, String>>,
}

#[cfg(test)]
impl Mock {
    pub(crate) fn new() -> Self {
        Self {
            responses: std::collections::BTreeMap::new(),
        }
    }

    pub(crate) fn insert_ok(&mut self, url: impl Into<String>, body: impl Into<Vec<u8>>) {
        self.responses.insert(url.into(), Ok(body.into()));
    }

    pub(crate) fn insert_err(&mut self, url: impl Into<String>, error: impl Into<String>) {
        self.responses.insert(url.into(), Err(error.into()));
    }
}

#[cfg(test)]
impl HttpTransport for Mock {
    fn get(&self, request: GetRequest<'_>) -> Result<Vec<u8>, String> {
        let GetRequest { url, max_bytes, .. } = request;
        let result = self
            .responses
            .get(url)
            .ok_or_else(|| format!("mock transport: unexpected URL {url}"))?;
        let bytes = result.as_ref().map_err(Clone::clone)?;
        if bytes.len() > max_bytes {
            return Err(format!(
                "mock transport: response for {url} exceeded {max_bytes} bytes"
            ));
        }
        Ok(bytes.clone())
    }
}
