//! The engine's bounded header-plus-media protocol; no source in arguments.

#[derive(clap::Args)]
pub(crate) struct Args {
    #[arg(long)]
    settings_json: String,
    #[arg(long)]
    expected_definition: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Header {
    protocol: String,
    unit: u32,
    units: u32,
    media_type: String,
    media_bytes: u64,
    selector: mneme_consolidation::recognition::UnitSelector,
}

pub(super) fn run(args: &Args) -> Result<std::process::ExitCode, crate::CliError> {
    let settings =
        mneme_desktop::notes::workers::handwriting::Settings::from_json(&args.settings_json)
            .map_err(crate::CliError::Message)?;
    let mut input = std::io::BufReader::new(std::io::stdin().lock());
    let header = read_header(&mut input).map_err(crate::CliError::Message)?;
    let page = match header.selector {
        mneme_consolidation::recognition::UnitSelector::Page { page } if page == header.unit => {
            page
        }
        mneme_consolidation::recognition::UnitSelector::Whole
            if header.unit == 0 && header.units == 1 =>
        {
            0
        }
        _ => {
            return Err(crate::CliError::Message(
                "handwriting worker received no admitted page selector".to_owned(),
            ));
        }
    };
    let mut media = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(input, header.media_bytes + 1),
        &mut media,
    )
    .map_err(super::failure)?;
    if media.len() as u64 != header.media_bytes {
        return Err(crate::CliError::Message(
            "original length differs from its recognition header".to_owned(),
        ));
    }
    let is_pdf = media.starts_with(b"%PDF-");
    if is_pdf != (header.media_type == "application/pdf") {
        return Err(crate::CliError::Message(
            "original type differs from its recognition header".to_owned(),
        ));
    }
    let answer = mneme_desktop::notes::workers::handwriting::recognize_page(
        &settings,
        &media,
        page,
        &args.expected_definition,
    )
    .map_err(crate::CliError::Message)?;
    let rendered = serde_json::to_string(&answer).map_err(super::failure)?;
    if rendered.len() >= 4 * 1024 * 1024 {
        return Err(crate::CliError::Message(
            "structured recognition output exceeds 4 MiB".to_owned(),
        ));
    }
    crate::write_stdout(&format!("{rendered}\n"))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn read_header(input: &mut impl std::io::BufRead) -> Result<Header, String> {
    let mut line = Vec::new();
    std::io::BufRead::read_until(&mut std::io::Read::take(input, 65_537), b'\n', &mut line)
        .map_err(|error| error.to_string())?;
    if line.len() > 65_536 || line.last() != Some(&b'\n') {
        return Err("recognition header is missing or exceeds 64 KiB".to_owned());
    }
    let header: Header = serde_json::from_slice(&line)
        .map_err(|error| format!("invalid recognition header: {error}"))?;
    if header.protocol != "mneme.recognition/1"
        || header.units == 0
        || header.units > 32
        || header.unit >= header.units
        || header.media_bytes > 256 * 1024 * 1024
        || !matches!(
            header.media_type.as_str(),
            "application/pdf" | "image/png" | "image/jpeg"
        )
    {
        return Err(
            "recognition header is outside this worker's protocol/input/page bounds".to_owned(),
        );
    }
    if header.media_type != "application/pdf"
        && (header.units != 1 || header.media_bytes > mneme_doc::images::MAX_ENCODED_BYTES as u64)
    {
        return Err("an image request must contain one page and at most 8 MiB".to_owned());
    }
    Ok(header)
}

#[cfg(test)]
mod tests {
    #[test]
    fn oversized_or_nonpage_requests_refuse_before_reading_originals() {
        for header in [
            serde_json::json!({"protocol":"mneme.recognition/1","unit":0,"units":33,"media-type":"application/pdf","media-bytes":1,"selector":{"kind":"page","page":0}}),
            serde_json::json!({"protocol":"mneme.recognition/1","unit":0,"units":1,"media-type":"image/png","media-bytes":268435457_u64,"selector":{"kind":"page","page":0}}),
            serde_json::json!({"protocol":"mneme.recognition/2","unit":0,"units":1,"media-type":"image/png","media-bytes":1,"selector":{"kind":"page","page":0}}),
            serde_json::json!({"protocol":"mneme.recognition/1","unit":0,"units":2,"media-type":"image/png","media-bytes":1,"selector":{"kind":"page","page":0}}),
            serde_json::json!({"protocol":"mneme.recognition/1","unit":0,"units":1,"media-type":"image/jpeg","media-bytes":8388609_u64,"selector":{"kind":"page","page":0}}),
        ] {
            assert!(super::read_header(&mut std::io::Cursor::new(format!("{header}\n"))).is_err());
        }
    }
}
