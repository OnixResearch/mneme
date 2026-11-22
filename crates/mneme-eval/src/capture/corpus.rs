pub(super) const JSON_LIMIT: u64 = 8 * 1024 * 1024;
pub(super) const ASSET_LIMIT: u64 = 256 * 1024 * 1024;
const REPORT_LIMIT: u64 = 256 * 1024 * 1024;

fn open_regular(path: &std::path::Path) -> Result<(std::fs::File, u64), String> {
    // Do not wait for a writer if a corpus path names (or is replaced by) a FIFO.
    let file = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map(std::fs::File::from)
    .map_err(|error| format!("{}: {error}", path.display()))?;
    let metadata = file.metadata().map_err(crate::capture::err)?;
    if !metadata.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    Ok((file, metadata.len()))
}

fn bounded_file(path: &std::path::Path, limit: u64) -> Result<std::fs::File, String> {
    let (file, len) = open_regular(path)?;
    if len > limit {
        return Err(format!(
            "{} exceeds its bound of {limit} bytes",
            path.display()
        ));
    }
    Ok(file)
}

pub(super) fn bytes(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = bounded_file(path, limit)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(file, limit.saturating_add(1)),
        &mut bytes,
    )
    .map_err(crate::capture::err)?;
    if u64::try_from(bytes.len()).map_or(true, |length| length > limit) {
        return Err(format!("{} grew past its bound", path.display()));
    }
    Ok(bytes)
}

pub(super) fn json<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<T, String> {
    serde_json::from_slice(&bytes(path, JSON_LIMIT)?)
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub(super) fn report_json<T: serde::de::DeserializeOwned>(
    path: &std::path::Path,
) -> Result<T, String> {
    serde_json::from_slice(&bytes(path, REPORT_LIMIT)?)
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(bytes))
}

pub(super) fn file_digest(path: &std::path::Path) -> Result<String, String> {
    let (file, _) = open_regular(path)?;
    let (digest, _) = digest_reader(file)?;
    Ok(digest)
}

fn digest_reader(mut input: impl std::io::Read) -> Result<(String, u64), String> {
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    let count = std::io::copy(&mut input, &mut hasher).map_err(crate::capture::err)?;
    Ok((format!("{:x}", sha2::Digest::finalize(hasher)), count))
}

pub(super) fn asset_path(
    root: &std::path::Path,
    asset: &crate::capture::Asset,
) -> Result<std::path::PathBuf, String> {
    if !mneme_kernel::text::is_canonical_relative_path(asset.path.as_bytes()) {
        return Err(format!(
            "asset {} path must be a canonical relative path",
            asset.id
        ));
    }
    // The lexical parent of a bare manifest filename is the current directory.
    let root = if root.as_os_str().is_empty() {
        std::path::Path::new(".")
    } else {
        root
    };
    let root = root.canonicalize().map_err(crate::capture::err)?;
    let path = root
        .join(&asset.path)
        .canonicalize()
        .map_err(crate::capture::err)?;
    if !path.starts_with(&root) {
        return Err(format!("asset {} escapes its corpus", asset.id));
    }
    Ok(path)
}

pub(super) fn original(
    root: &std::path::Path,
    asset: &crate::capture::Asset,
) -> Result<Vec<u8>, String> {
    let bytes = bytes(&asset_path(root, asset)?, ASSET_LIMIT)?;
    check_digest(asset, &digest(&bytes))?;
    Ok(bytes)
}

/// Verify an original without materializing it in memory. Intake still hashes
/// the actual bytes it reads in case the input changes after preflight.
pub(super) fn verify_original(
    root: &std::path::Path,
    asset: &crate::capture::Asset,
) -> Result<(), String> {
    let path = asset_path(root, asset)?;
    let file = bounded_file(&path, ASSET_LIMIT)?;
    let (actual, count) = digest_reader(std::io::Read::take(file, ASSET_LIMIT.saturating_add(1)))?;
    if count > ASSET_LIMIT {
        return Err(format!("asset {} grew past its bound", asset.id));
    }
    check_digest(asset, &actual)
}

fn check_digest(asset: &crate::capture::Asset, actual: &str) -> Result<(), String> {
    if actual != asset.sha256 {
        return Err(format!("asset {} digest differs", asset.id));
    }
    Ok(())
}

pub(super) fn validate(corpus: &crate::capture::Corpus) -> Result<(), String> {
    if corpus.version != super::VERSION
        || corpus.identity.trim().is_empty()
        || corpus.license.trim().is_empty()
        || corpus.assets.is_empty()
        || corpus.assets.len() > 1000
    {
        return Err("unsupported, unlicensed, empty or oversized capture corpus".to_owned());
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut paths = std::collections::BTreeSet::new();
    for asset in &corpus.assets {
        if !opaque_id(&asset.id)
            || !ids.insert(&asset.id)
            || !paths.insert(&asset.path)
            || asset.sha256.len() != 64
            || !mneme_kernel::text::is_lower_hex(asset.sha256.as_bytes())
        {
            return Err(format!(
                "asset {} has a duplicate/invalid id, path or SHA-256",
                asset.id
            ));
        }
    }
    // Copies of the same bytes are not an independently held-out example.
    for a in &corpus.assets {
        if corpus
            .assets
            .iter()
            .any(|b| b.sha256 == a.sha256 && a.split != b.split)
        {
            return Err(format!(
                "asset {} duplicates bytes across development and held-out splits",
                a.id
            ));
        }
    }
    Ok(())
}

fn opaque_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

pub(super) fn validate_profile(profile: &crate::capture::Profile) -> Result<(), String> {
    let thresholds = &profile.thresholds;
    let fractions = [
        thresholds.min_coverage,
        thresholds.min_region_iou,
        thresholds.max_reading_order_error,
        thresholds.min_product_success,
    ];
    let maxima = [
        thresholds.max_audio_wer,
        thresholds.max_page_cer,
        thresholds.max_page_wer,
        thresholds.max_technical_error,
        thresholds.max_number_error,
        thresholds.max_seek_error_ms,
        thresholds.max_formula_cer,
    ];
    let optional = [
        thresholds.max_real_time_factor,
        thresholds.max_stable_text_ms,
        thresholds.max_human_correction_ms,
    ];
    if profile.version != super::VERSION
        || !opaque_id(&profile.arm)
        || !(1..=16).contains(&profile.repetitions)
        || !profile.configuration.is_absolute()
        || !profile.reprocess_configuration.is_absolute()
        || fractions
            .iter()
            .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
        || maxima
            .iter()
            .any(|value| !value.is_finite() || *value < 0.0)
        || optional
            .iter()
            .flatten()
            .any(|value| !value.is_finite() || *value < 0.0)
        || profile.allowed_vocabulary.len() > 128
        || profile
            .allowed_vocabulary
            .iter()
            .any(|word| word.is_empty() || word.len() > 128)
    {
        return Err(
            "profile identity, bounds, paths, vocabulary or thresholds are invalid".to_owned(),
        );
    }
    Ok(())
}

pub(super) fn validate_truth(
    truth: &crate::capture::Truth,
    corpus: &crate::capture::Corpus,
) -> Result<(), String> {
    validate_truth_identity(truth, corpus)?;
    let mut ids = std::collections::BTreeSet::new();
    for case in &truth.cases {
        validate_truth_case(case, corpus, &mut ids)?;
    }
    Ok(())
}

fn validate_truth_identity(
    truth: &crate::capture::Truth,
    corpus: &crate::capture::Corpus,
) -> Result<(), String> {
    if truth.version != super::VERSION
        || truth.corpus != corpus.identity
        || truth.author.trim().is_empty()
        || truth.method.trim().is_empty()
        || truth.cases.len() != corpus.assets.len()
    {
        return Err(
            "truth must identify its independent author/method and cover every original".to_owned(),
        );
    }
    Ok(())
}

fn validate_truth_case<'a>(
    case: &'a crate::capture::TruthCase,
    corpus: &crate::capture::Corpus,
    ids: &mut std::collections::BTreeSet<&'a str>,
) -> Result<(), String> {
    if !ids.insert(case.asset.as_str())
        || !corpus.assets.iter().any(|asset| asset.id == case.asset)
        || case.transcript.len() > 128 * 1024
        || case.segments.len() > 1024
        || case.queries.len() > 32
        || case.corrections.len() > 32
    {
        return Err(format!(
            "truth {} has an invalid population or scoring bound",
            case.asset
        ));
    }
    let modality = corpus
        .assets
        .iter()
        .find(|asset| asset.id == case.asset)
        .ok_or("truth original missing")?
        .modality;
    let segments = validate_case_segments(case, modality)?;
    if case
        .technical
        .iter()
        .chain(&case.numbers)
        .any(|word| super::scoring::words(word).is_empty())
    {
        return Err(format!(
            "truth {} has an empty technical/name target",
            case.asset
        ));
    }
    for correction in &case.corrections {
        if !segments.contains(correction.target.as_str())
            || correction.replacement.is_empty()
            || correction.replacement.len() > 32 * 1024
            || correction.query.is_empty()
            || correction.query.chars().count() > mneme_notes::search::SEARCH_QUERY_LIMIT
        {
            return Err(format!(
                "truth {} has an invalid correction target",
                case.asset
            ));
        }
    }
    if case
        .queries
        .iter()
        .any(|query| query.is_empty() || query.chars().count() > 200)
    {
        return Err(format!("truth {} has an invalid search query", case.asset));
    }
    // A plain query means exactly what production search matches, so the
    // scorer can tell a search defect from words the recognizer never wrote.
    if case
        .queries
        .iter()
        .chain(case.corrections.iter().map(|correction| &correction.query))
        .any(|query| !super::scoring::is_plain_query(query))
    {
        return Err(format!(
            "truth {} has a search query with search syntax; queries are plain words without quotes, a leading - or /, OR, or a tag/path/file/line/task field",
            case.asset
        ));
    }
    Ok(())
}

fn validate_case_segments(
    case: &crate::capture::TruthCase,
    modality: super::Modality,
) -> Result<std::collections::BTreeSet<&str>, String> {
    let mut segments = std::collections::BTreeSet::new();
    let mut orders = std::collections::BTreeSet::new();
    for segment in &case.segments {
        if !segments.insert(segment.id.as_str())
            || segment.order.is_some_and(|order| !orders.insert(order))
            || segment.id.is_empty()
            || segment.text.len() > 128 * 1024
            || !valid_location(&segment.location)
            || !matches!(
                (modality, &segment.location),
                (
                    super::Modality::Audio,
                    crate::capture::Location::Audio { .. }
                ) | (
                    super::Modality::Page | super::Modality::Pdf,
                    crate::capture::Location::Region { .. }
                ) | (
                    super::Modality::Ink,
                    crate::capture::Location::Strokes { .. }
                )
            )
        {
            return Err(format!(
                "truth {} has invalid segments/order/locations",
                case.asset
            ));
        }
    }
    Ok(segments)
}

pub(super) fn valid_location(location: &crate::capture::Location) -> bool {
    match location {
        crate::capture::Location::Audio {
            start_ms, end_ms, ..
        } => start_ms.is_finite() && end_ms.is_finite() && *start_ms >= 0.0 && end_ms > start_ms,
        crate::capture::Location::Region {
            x,
            y,
            width,
            height,
            ..
        } => {
            [x, y, width, height].iter().all(|v| v.is_finite())
                && *x >= 0.0
                && *y >= 0.0
                && *width > 0.0
                && *height > 0.0
                && x + width <= 1.0 + 1e-9
                && y + height <= 1.0 + 1e-9
        }
        crate::capture::Location::Strokes { layer, strokes, .. } => {
            !layer.is_empty()
                && !strokes.is_empty()
                && strokes.len() <= 4096
                && strokes.iter().all(|stroke| !stroke.is_empty())
                && strokes
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    == strokes.len()
        }
    }
}

pub(super) fn create_json(
    path: &std::path::Path,
    value: &impl serde::Serialize,
) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(crate::capture::err)?;
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(crate::capture::err)?;
    std::io::Write::write_all(&mut file, &bytes).map_err(crate::capture::err)?;
    file.sync_all().map_err(crate::capture::err)
}

pub(super) fn atomic_json(
    path: &std::path::Path,
    value: &impl serde::Serialize,
) -> Result<(), String> {
    let parent = path.parent().ok_or("report has no parent directory")?;
    let bytes = serde_json::to_vec_pretty(value).map_err(crate::capture::err)?;
    if bytes.len() as u64 > REPORT_LIMIT {
        return Err(
            "capture report exceeded 256 MiB; earlier durable evidence remains intact".to_owned(),
        );
    }
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(crate::capture::err)?;
    std::io::Write::write_all(&mut file, &bytes).map_err(crate::capture::err)?;
    file.as_file().sync_all().map_err(crate::capture::err)?;
    file.persist(path).map_err(crate::capture::err)?;
    std::fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(crate::capture::err)
}
