//! Poppler is optional, explicitly selected and bounded. Its default MediaBox
//! (not CropBox) is shared by worker and display.

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Renderer {
    pdfinfo: std::path::PathBuf,
    pdftoppm: std::path::PathBuf,
    prlimit: std::path::PathBuf,
}

const TOOL_MEMORY: u64 = 1024 * 1024 * 1024;
/// One core renders a phone-scanned page (a 3000x4000 JPEG) at `SIDE` in
/// about 24 s, mostly PNG encoding; a 30 s bound failed such a page on a
/// loaded machine. The bound keeps about five times that headroom.
const TOOL_SECONDS: u64 = 120;
const SIDE: u32 = 4096;

impl Renderer {
    pub fn load(directory: Option<&std::path::Path>) -> Result<Option<Self>, String> {
        let Some(directory) = directory else {
            return Ok(None);
        };
        let path = directory.join("page-renderer.json");
        if !path.try_exists().map_err(|error| error.to_string())? {
            return Ok(None);
        }
        let bytes = super::process::bounded_file(&path, super::process::CONFIG_BYTES)?;
        Self::from_json(std::str::from_utf8(&bytes).map_err(|error| error.to_string())?).map(Some)
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        if json.len() as u64 > super::process::CONFIG_BYTES {
            return Err("renderer configuration exceeds 64 KiB".to_owned());
        }
        let renderer: Self = serde_json::from_str(json)
            .map_err(|error| format!("invalid page renderer: {error}"))?;
        renderer.check()?;
        Ok(renderer)
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        if [&self.pdfinfo, &self.pdftoppm, &self.prlimit]
            .iter()
            .any(|path| !path.is_absolute())
        {
            return Err("page renderer executable paths must be absolute".to_owned());
        }
        Ok(())
    }

    pub fn identity(&self) -> Result<String, String> {
        self.check()?;
        Ok(format!(
            "Poppler MediaBox; scale-to={SIDE}; PNG; AS={TOOL_MEMORY}; wall/CPU={TOOL_SECONDS}s; pdfinfo={} sha256:{}; pdftoppm={} sha256:{}; prlimit={} sha256:{}",
            self.pdfinfo.display(),
            super::process::file_digest(&self.pdfinfo)?,
            self.pdftoppm.display(),
            super::process::file_digest(&self.pdftoppm)?,
            self.prlimit.display(),
            super::process::file_digest(&self.prlimit)?,
        ))
    }

    pub fn page_count(&self, bytes: &[u8]) -> Result<u32, String> {
        check_pdf(bytes)?;
        let scratch = super::process::scratch("mneme-page-info-")?;
        let original = scratch.path().join("original.pdf");
        std::fs::write(&original, bytes).map_err(|error| error.to_string())?;
        let args = vec!["-isodates".into(), original.into_os_string()];
        let mut process = super::process::spawn(
            &self.prlimit,
            super::process::Tool {
                path: &self.pdfinfo,
                args: &args,
                directory: scratch.path(),
                environment: &[],
            },
            super::process::Budget {
                memory: TOOL_MEMORY,
                output: 64 * 1024,
                seconds: TOOL_SECONDS,
            },
        )?;
        let output = process.wait(TOOL_SECONDS, None)?;
        count_from_info(std::str::from_utf8(&output).map_err(|error| error.to_string())?)
    }

    pub fn render(&self, bytes: &[u8], page: u32) -> Result<super::PageImage, String> {
        self.render_decoded(bytes, page).map(|(page, _)| page)
    }

    pub(crate) fn render_decoded(
        &self,
        bytes: &[u8],
        page: u32,
    ) -> Result<(super::PageImage, mneme_doc::images::Decoded), String> {
        check_pdf(bytes)?;
        let count = self.page_count(bytes)?;
        if page >= count {
            return Err(format!("page {page} is outside the {count}-page PDF"));
        }
        let scratch = super::process::scratch("mneme-page-render-")?;
        let original = scratch.path().join("original.pdf");
        std::fs::write(&original, bytes).map_err(|error| error.to_string())?;
        let number = page
            .checked_add(1)
            .ok_or("page number overflow")?
            .to_string();
        let args = vec![
            "-f".into(),
            number.clone().into(),
            "-l".into(),
            number.into(),
            "-singlefile".into(),
            "-scale-to".into(),
            SIDE.to_string().into(),
            "-png".into(),
            original.into_os_string(),
        ];
        let mut process = super::process::spawn(
            &self.prlimit,
            super::process::Tool {
                path: &self.pdftoppm,
                args: &args,
                directory: scratch.path(),
                environment: &[],
            },
            super::process::Budget {
                memory: TOOL_MEMORY,
                output: super::MAX_PAGE_RENDER_BYTES as u64,
                seconds: TOOL_SECONDS,
            },
        )?;
        let png = process.wait(TOOL_SECONDS, None)?;
        let decoded = decode_render(&png)?;
        let (width, height) = (decoded.width, decoded.height);
        Ok((
            super::PageImage {
                bytes: png,
                width,
                height,
                is_rendered: true,
            },
            decoded,
        ))
    }
}

fn check_pdf(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > super::MAX_PAGES_ORIGINAL_BYTES || !bytes.starts_with(b"%PDF-") {
        return Err("PDF input must be a PDF of at most 256 MiB".to_owned());
    }
    Ok(())
}

fn count_from_info(info: &str) -> Result<u32, String> {
    let mut count = None;
    for line in info.lines() {
        if let Some(encryption) = line.strip_prefix("Encrypted:")
            && !encryption.trim_start().starts_with("no")
        {
            return Err("encrypted PDFs are not admitted".to_owned());
        }
        if let Some(pages) = line.strip_prefix("Pages:") {
            if count.is_some() {
                return Err("pdfinfo returned ambiguous page counts".to_owned());
            }
            count = Some(
                pages
                    .trim()
                    .parse::<u32>()
                    .map_err(|error| format!("invalid PDF page count: {error}"))?,
            );
        }
    }
    count
        .filter(|count| (1..=super::MAX_PAGE_COUNT).contains(count))
        .ok_or_else(|| "PDF has no admitted page count (1 through 32)".to_owned())
}

// image::Limits is #[non_exhaustive]: it can only be built from its default.
#[allow(unknown_lints, explicit_defaults)]
pub(crate) fn decode_render(bytes: &[u8]) -> Result<mneme_doc::images::Decoded, String> {
    if bytes.len() > super::MAX_PAGE_RENDER_BYTES {
        return Err("rendered PNG exceeds 64 MiB".to_owned());
    }
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(SIDE);
    limits.max_image_height = Some(SIDE);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|error| format!("invalid bounded page render: {error}"))?;
    let dimensions = (image.width(), image.height());
    if dimensions.0 == 0
        || dimensions.1 == 0
        || u64::from(dimensions.0) * u64::from(dimensions.1) > super::MAX_PAGE_RENDER_PIXELS
    {
        return Err("rendered page exceeds its decoded pixel bound".to_owned());
    }
    Ok(mneme_doc::images::Decoded {
        media_type: "image/png",
        width: dimensions.0,
        height: dimensions.1,
        rgba: image.into_rgba8().into_raw(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn encrypted_ambiguous_and_oversized_documents_are_not_admitted() {
        for info in [
            "Pages: 33\nEncrypted: no",
            "Pages: 0",
            "Pages: 1\nEncrypted: yes",
            "Pages: 2\nPages: 1",
            "Pages: many",
        ] {
            assert!(super::count_from_info(info).is_err(), "{info}");
        }
        assert_eq!(
            super::count_from_info("Pages: 2\nEncrypted: no").expect("page count"),
            2
        );
    }
}
