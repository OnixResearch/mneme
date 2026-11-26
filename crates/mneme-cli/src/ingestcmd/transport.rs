//! Bounded, mockable HTTP transport for explicit `mneme ingest` commands.

/// Maximum metadata response size (4 MiB).
pub(crate) const MAX_METADATA_BYTES: usize = 4 * 1024 * 1024;
/// Maximum retained PDF size (256 MiB, matching `mneme pages`).
pub(crate) const MAX_PDF_BYTES: usize = 256 * 1024 * 1024;

/// Synchronous HTTP GET transport abstraction so all unit tests run offline.
pub(crate) trait HttpTransport {
    fn get(&self, url: &str, accept: &str, max_bytes: usize) -> Result<Vec<u8>, String>;
}

/// Production HTTP transport backed by `curl` (HTTPS/HTTP with redirects and timeouts).
pub(crate) struct CurlTransport;

impl HttpTransport for CurlTransport {
    fn get(&self, url: &str, accept: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err(format!("refusing non-HTTP(S) URL: {url}"));
        }
        let max_bytes_str = max_bytes.to_string();
        let accept_header = format!("Accept: {accept}");
        let output = std::process::Command::new("curl")
            .args([
                "--fail-with-body",
                "--silent",
                "--show-error",
                "--location",
                "--max-time",
                "30",
                "--max-filesize",
                &max_bytes_str,
                "-H",
                &accept_header,
                "-H",
                "User-Agent: mneme-cli/0.1 (bibliographic-ingest)",
                "--",
                url,
            ])
            .output()
            .map_err(|error| format!("failed to invoke curl for {url}: {error}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = stderr.trim();
            return Err(if detail.is_empty() {
                format!("HTTP fetch failed for {url} (status {})", output.status)
            } else {
                format!("HTTP fetch failed for {url}: {detail}")
            });
        }

        if output.stdout.len() > max_bytes {
            return Err(format!(
                "response from {url} exceeded {max_bytes} byte limit ({} bytes)",
                output.stdout.len()
            ));
        }

        Ok(output.stdout)
    }
}

#[cfg(test)]
pub(crate) struct MockTransport {
    responses: std::collections::BTreeMap<String, Result<Vec<u8>, String>>,
}

#[cfg(test)]
impl MockTransport {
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
impl HttpTransport for MockTransport {
    fn get(&self, url: &str, _accept: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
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
