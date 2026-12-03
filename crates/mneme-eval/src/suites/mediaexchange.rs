//! Acceptance cases for media exchange: a recording larger than a signed
//! bundle travels beside it as chunks through the shared exchange folder,
//! waits visibly while it arrives, and brings its recognized passages once
//! every chunk checks out; forgetting reaches a transfer in flight.
//!
//! Each case runs the real `mneme exchange` commands of two devices, each
//! with its own configuration directory for its key and trust, between two
//! vaults. The recording is transcribed on the first device by the voice
//! note stand-ins; the second device has the note that embeds it, as a
//! synchronized vault brings it.

use serde::Deserialize;

const DEVICE_A: &str = "device-a";
const DEVICE_B: &str = "device-b";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TransferCase {
    title: String,
    /// Seconds of the recording: 16 kHz mono, about 32 KB a second.
    seconds: u32,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    let transfer: TransferCase = super::ui::decode(case)?;
    match case.id.as_str() {
        "a-recording-larger-than-a-bundle-arrives-and-its-passages-play" => arrival_case(&transfer),
        "an-interrupted-transfer-resumes-and-a-corrupt-chunk-is-reported" => {
            resumption_case(&transfer)
        }
        "forgetting-during-a-transfer-keeps-the-recording-and-its-text-away" => {
            forgetting_case(&transfer)
        }
        "a-small-recording-travels-inside-its-bundle" => small_case(&transfer),
        "a-transfer-that-cannot-start-holds-back-no-other" => bound_case(&transfer),
        "a-newer-bundle-arrives-before-an-older-partial-bundle" => reordered_case(&transfer),
        other => Err(format!("unknown media exchange acceptance case {other}")),
    }
}

/// Run media exchange cases over two vaults and the `mneme exchange`
/// folder transport.
pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/media-exchange", "media-exchange", run_case)
}

/// Two devices: their vaults, their configuration directories and the
/// folder they share.
struct Devices {
    /// The scope the first device shares and the second accepts.
    scope: mneme_core::ScopeId,
    folder: tempfile::TempDir,
    a: super::voicenotes::Space,
    a_config: tempfile::TempDir,
    b: super::voicenotes::Space,
    b_config: tempfile::TempDir,
}

/// A recording made and transcribed on the first device, and its note on
/// the second.
struct Shared {
    capture: mneme_core::SourcePin,
    bytes: Vec<u8>,
    passages: super::voicenotes::Passages,
    note_on_b: mneme_core::RecordId,
}

fn audio_target(capture: mneme_core::SourcePin) -> String {
    mneme_notes::linking::media::target(mneme_notes::linking::media::Medium::Audio, capture)
}

impl Devices {
    fn new() -> Result<Self, String> {
        Ok(Devices {
            scope: super::ui::scope()?,
            folder: tempfile::tempdir().map_err(super::voicenotes::err)?,
            a: super::voicenotes::Space::new()?,
            a_config: tempfile::tempdir().map_err(super::voicenotes::err)?,
            b: super::voicenotes::Space::new()?,
            b_config: tempfile::tempdir().map_err(super::voicenotes::err)?,
        })
    }

    /// Run `mneme` with one device's configuration and read its JSON.
    fn mneme(config: &std::path::Path, arguments: &[&str]) -> Result<serde_json::Value, String> {
        let output = std::process::Command::new(super::voicenotes::running_program()?)
            .args(arguments)
            .env("XDG_CONFIG_HOME", config)
            .output()
            .map_err(super::voicenotes::err)?;
        if !output.status.success() {
            return Err(format!(
                "mneme {arguments:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        serde_json::from_slice(&output.stdout).map_err(super::voicenotes::err)
    }

    /// Export the first device's records and the chunks of its large
    /// sources.
    fn export(&self) -> Result<serde_json::Value, String> {
        self.export_scope(&self.scope)
    }

    /// Export what the first device holds in one scope.
    fn export_scope(&self, scope: &mneme_core::ScopeId) -> Result<serde_json::Value, String> {
        Self::mneme(
            self.a_config.path(),
            &[
                "exchange",
                "export",
                &self.a.temp.path().to_string_lossy(),
                &self.folder.path().to_string_lossy(),
                "--device",
                DEVICE_A,
                "--scope",
                &scope.to_string(),
            ],
        )
    }

    /// Let the second device trust the first for the vaults' scope.
    fn trust(&self, export: &serde_json::Value) -> Result<(), String> {
        let key = export["publicKey"]
            .as_str()
            .ok_or("the export has no key")?;
        Self::mneme(
            self.b_config.path(),
            &[
                "exchange",
                "trust",
                "--issuer",
                DEVICE_A,
                "--public-key",
                key,
                "--scope",
                &self.scope.to_string(),
            ],
        )
        .map(drop)
    }

    /// Import what the folder holds into the second device.
    fn import(&self) -> Result<serde_json::Value, String> {
        Self::mneme(
            self.b_config.path(),
            &[
                "exchange",
                "import",
                &self.b.temp.path().to_string_lossy(),
                &self.folder.path().to_string_lossy(),
                "--device",
                DEVICE_B,
            ],
        )
    }

    /// Record and transcribe on the first device; give the second the note
    /// that embeds the recording, as a synchronized vault would.
    fn record(&self, transfer: &TransferCase) -> Result<Shared, String> {
        let spoken = super::voicenotes::spoken(transfer.seconds);
        let bytes = super::voicenotes::wav(&spoken, transfer.seconds)?;
        let imported = self.a.import_wav(&bytes, &transfer.title)?;
        let report = self.a.transcribe("words", imported.capture)?;
        if report.state != mneme_consolidation::recognition::JobState::Complete {
            return Err(format!("the recording was not transcribed: {report:?}"));
        }
        let passages =
            super::voicenotes::passages_in(&self.a.vault, imported.document, imported.capture)?;
        let note_on_b = self.recorded_note_on_b(&imported, &audio_target(imported.capture))?;
        Ok(Shared {
            capture: imported.capture,
            bytes,
            passages,
            note_on_b,
        })
    }

    /// Give the second device the note that embeds the recording's media.
    fn recorded_note_on_b(
        &self,
        imported: &mneme_desktop::model::media::intake::ImportedAudio,
        target: &str,
    ) -> Result<mneme_core::RecordId, String> {
        let title = &imported.title;
        self.b
            .vault
            .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
                title,
                format: mneme_notes::Format::Markdown,
                source: &format!("# {title}\n\n![{title}]({target})\n"),
            })
            .map_err(super::voicenotes::err)
    }

    /// The chunk files of each exported asset, in order, by digest: the order
    /// in which an import offers them.
    fn asset_chunk_files(
        &self,
        export: &serde_json::Value,
    ) -> Result<Vec<(String, Vec<std::path::PathBuf>)>, String> {
        let assets = export["assets"]
            .as_array()
            .ok_or_else(|| format!("the export carried no assets: {export}"))?;
        let mut files = Vec::with_capacity(assets.len());
        for asset in assets {
            let digest = asset["digest"].as_str().ok_or("the asset has no digest")?;
            let count = asset["chunks"].as_u64().ok_or("the asset has no chunks")?;
            let directory = self
                .folder
                .path()
                .join(DEVICE_A)
                .join("assets")
                .join(digest);
            let paths = (0..count)
                .map(|index| directory.join(format!("{index}.chunk")))
                .collect();
            files.push((digest.to_owned(), paths));
        }
        files.sort();
        Ok(files)
    }

    /// The chunk files of the one exported asset, in order.
    fn chunk_files(&self, export: &serde_json::Value) -> Result<Vec<std::path::PathBuf>, String> {
        let mut assets = self.asset_chunk_files(export)?;
        match (assets.pop(), assets.is_empty()) {
            (Some((_, files)), true) => Ok(files),
            _ => Err(format!("the export did not carry one asset: {export}")),
        }
    }

    /// Let the second device trust no other device.
    fn revoke_trust(&self) -> Result<(), String> {
        let path = self
            .b_config
            .path()
            .join("mneme")
            .join("exchange")
            .join("trust.json");
        std::fs::write(
            &path,
            r#"{"schema":"mneme-record-exchange-trust-v2","peers":{}}"#,
        )
        .map_err(super::voicenotes::err)?;
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .map_err(super::voicenotes::err)
    }

    /// Fill the second device's pending transfers to their bound with a
    /// sparse leftover inside the transfer of the asset with `digest`, as a
    /// crashed write would leave it, and return the leftover.
    fn leftover_at_bound(&self, digest: &str) -> Result<std::path::PathBuf, String> {
        let transfers = self.b.temp.path().join("transfers");
        let owners = std::fs::read_dir(&transfers)
            .map_err(super::voicenotes::err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(super::voicenotes::err)?;
        let [owner] = owners.as_slice() else {
            return Err(format!(
                "expected one device's transfers, found {}",
                owners.len()
            ));
        };
        // A transfer a bundle names, of a trusted device: no import releases it.
        let leftover = owner.path().join(digest).join(".incoming-crashed");
        std::fs::File::create(&leftover)
            .and_then(|file| file.set_len(mneme_memory::exchange::MAX_TRANSFER_BYTES))
            .map_err(super::voicenotes::err)?;
        Ok(leftover)
    }

    /// How the second device shows the recording.
    fn medium_on_b(&self, shared: &Shared) -> Result<mneme_desktop::model::media::Medium, String> {
        let review = self
            .b
            .vault
            .media_review(shared.note_on_b)
            .map_err(super::voicenotes::err)?;
        review
            .medium(shared.capture)
            .cloned()
            .ok_or_else(|| "the note on the second device lost its recording".to_owned())
    }

    /// The second device holds the recording whole, with the first device's
    /// passages.
    fn arrived(&self, shared: &Shared) -> Result<(), String> {
        let medium = self.medium_on_b(shared)?;
        if medium.original != mneme_desktop::model::media::Original::Retained {
            return Err(format!(
                "the recording did not arrive: {:?}",
                medium.original
            ));
        }
        if self
            .b
            .vault
            .audio_bytes(shared.capture)
            .map_err(super::voicenotes::err)?
            != shared.bytes
        {
            return Err("the arrived recording differs from the original".to_owned());
        }
        let passages =
            super::voicenotes::passages_in(&self.b.vault, shared.note_on_b, shared.capture)?;
        if passages != shared.passages {
            return Err(format!("the passages changed in transfer: {passages:?}"));
        }
        Ok(())
    }
}

/// The pending assets an import reports, as `(received, total)`.
fn pending(report: &serde_json::Value) -> Vec<(u64, u64)> {
    report["pendingAssets"]
        .as_array()
        .map(|assets| {
            assets
                .iter()
                .filter_map(|asset| {
                    Some((asset["receivedChunks"].as_u64()?, asset["chunks"].as_u64()?))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn arrival_case(transfer: &TransferCase) -> Result<(), String> {
    let devices = Devices::new()?;
    let shared = devices.record(transfer)?;
    let export = devices.export()?;
    devices.trust(&export)?;
    let chunks = devices.chunk_files(&export)?;
    let total = u32::try_from(chunks.len()).map_err(super::voicenotes::err)?;
    if total < 2 {
        return Err(format!(
            "a {} s recording was not cut into chunks",
            transfer.seconds
        ));
    }
    // Nothing is synchronized yet: the import opens the transfer, empty.
    let held = take_chunks(&chunks)?;
    devices.import()?;
    bound_stops_a_new_transfer(&devices, &chunks, &held)?;
    // With room again, every part but the last arrives.
    let first = devices.import()?;
    let waiting = devices.medium_on_b(&shared)?;
    let is_arriving = waiting.original
        == mneme_desktop::model::media::Original::Arriving {
            received: total.saturating_sub(1),
            total,
        };
    if !is_arriving || !waiting.selected.is_empty() {
        return Err(format!(
            "a recording still arriving was shown as {:?} with {} texts; the import said {first}",
            waiting.original,
            waiting.selected.len()
        ));
    }
    put_chunks(&chunks, &held)?;
    let second = devices.import()?;
    if !pending(&second).is_empty() {
        return Err(format!("the recording is still pending: {second}"));
    }
    devices.arrived(&shared)?;
    other_scope_stays_unnamed(transfer)
}

/// Read and remove chunk files, as if they were not synchronized yet.
fn take_chunks(chunks: &[std::path::PathBuf]) -> Result<Vec<Vec<u8>>, String> {
    chunks
        .iter()
        .map(|path| {
            let bytes = std::fs::read(path).map_err(super::voicenotes::err)?;
            std::fs::remove_file(path).map_err(super::voicenotes::err)?;
            Ok(bytes)
        })
        .collect()
}

/// Synchronize chunk files again.
fn put_chunks(chunks: &[std::path::PathBuf], held: &[Vec<u8>]) -> Result<(), String> {
    for (path, bytes) in chunks.iter().zip(held) {
        std::fs::write(path, bytes).map_err(super::voicenotes::err)?;
    }
    Ok(())
}

/// At the pending bound a transfer cannot start: the import keeps none of
/// its chunks, says so and still imports. The bound is lifted afterwards,
/// with every part but the last synchronized.
fn bound_stops_a_new_transfer(
    devices: &Devices,
    chunks: &[std::path::PathBuf],
    held: &[Vec<u8>],
) -> Result<(), String> {
    let digest = chunks
        .first()
        .and_then(|chunk| chunk.parent())
        .and_then(std::path::Path::file_name)
        .and_then(std::ffi::OsStr::to_str)
        .ok_or("the chunks have no asset directory")?;
    let leftover = devices.leftover_at_bound(digest)?;
    let count = chunks.len().saturating_sub(1);
    put_chunks(
        chunks.get(..count).unwrap_or_default(),
        held.get(..count).unwrap_or_default(),
    )?;
    let bounded = devices.import()?;
    let total = u64::try_from(chunks.len()).map_err(super::voicenotes::err)?;
    let is_bounded = bounded["transferBoundReached"].as_bool() == Some(true)
        && pending(&bounded) == [(0, total)];
    if !is_bounded {
        return Err(format!(
            "the pending bound did not hold the transfer back: {bounded}"
        ));
    }
    std::fs::remove_file(&leftover).map_err(super::voicenotes::err)
}

/// An original of a scope the second vault does not show is never named as
/// arriving there, though its transfer waits in the same workspace.
fn other_scope_stays_unnamed(transfer: &TransferCase) -> Result<(), String> {
    let mut devices = Devices::new()?;
    devices.scope = super::ui::other_scope()?;
    devices.a.vault =
        mneme_desktop::notes::Vault::open(devices.a.temp.path(), "ui-eval", devices.scope.clone());
    let shared = devices.record(transfer)?;
    let export = devices.export()?;
    devices.trust(&export)?;
    let chunks = devices.chunk_files(&export)?;
    let last = chunks.last().ok_or("the asset has no chunk files")?;
    std::fs::remove_file(last).map_err(super::voicenotes::err)?;
    let report = devices.import()?;
    if pending(&report).is_empty() {
        return Err(format!(
            "the other scope's recording is not arriving: {report}"
        ));
    }
    let review = devices
        .b
        .vault
        .media_review(shared.note_on_b)
        .map_err(super::voicenotes::err)?;
    let shown = review.medium(shared.capture).map(|medium| &medium.original);
    if let Some(original @ mneme_desktop::model::media::Original::Arriving { .. }) = shown {
        return Err(format!(
            "an original of another scope was shown as {original:?}"
        ));
    }
    // Once the first device is retired and no longer trusted, what it sent is
    // released.
    std::fs::remove_dir_all(devices.folder.path().join(DEVICE_A))
        .map_err(super::voicenotes::err)?;
    devices.revoke_trust()?;
    let released = devices.import()?;
    if released["releasedTransfers"].as_u64() != Some(1) || !pending(&released).is_empty() {
        return Err(format!(
            "a device no longer trusted kept its transfer: {released}"
        ));
    }
    Ok(())
}

fn resumption_case(transfer: &TransferCase) -> Result<(), String> {
    let devices = Devices::new()?;
    let shared = devices.record(transfer)?;
    let export = devices.export()?;
    devices.trust(&export)?;
    let chunks = devices.chunk_files(&export)?;
    let (Some(first_chunk), Some(last_chunk)) = (chunks.first(), chunks.last()) else {
        return Err("the asset has no chunk files".to_owned());
    };
    let total = u64::try_from(chunks.len()).map_err(super::voicenotes::err)?;
    if total < 3 {
        return Err(format!(
            "a {} s recording was not cut into three chunks",
            transfer.seconds
        ));
    }
    let second_chunk = chunks.get(1).ok_or("the asset has no second chunk")?;
    // One chunk damaged in place, one grown past its length, one not
    // synchronized yet.
    let mut damaged = std::fs::read(first_chunk).map_err(super::voicenotes::err)?;
    let byte = damaged.get_mut(100).ok_or("the first chunk is too short")?;
    *byte ^= 0x5a;
    std::fs::write(first_chunk, &damaged).map_err(super::voicenotes::err)?;
    let mut grown = std::fs::read(second_chunk).map_err(super::voicenotes::err)?;
    grown.extend_from_slice(b"trailing bytes");
    std::fs::write(second_chunk, &grown).map_err(super::voicenotes::err)?;
    std::fs::remove_file(last_chunk).map_err(super::voicenotes::err)?;
    let interrupted = devices.import()?;
    let rejected = interrupted["bundles"][0]["chunks"]["rejected"]
        .as_array()
        .map(|rejected| {
            rejected
                .iter()
                .filter_map(|chunk| Some((chunk["chunk"].as_u64()?, chunk["reason"].as_str()?)))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let expected = [
        (0, "does not match its signed manifest"),
        (1, "is longer than its chunk"),
    ];
    if rejected != expected || pending(&interrupted) != [(total.saturating_sub(3), total)] {
        return Err(format!(
            "the damaged, grown and missing chunks were not reported: {interrupted}"
        ));
    }
    bundle_left_mid_transfer(&devices, &interrupted)?;
    // The next export puts the vault's bytes back in all three places.
    let repaired = devices.export()?;
    if repaired["assets"][0]["writtenChunks"].as_u64() != Some(3) {
        return Err(format!(
            "the export did not replace the bad chunks: {repaired}"
        ));
    }
    devices.import()?;
    devices.arrived(&shared)?;
    let repeated = devices.import()?;
    let total_of = |key: &str| {
        repeated["bundles"].as_array().map_or(0, |bundles| {
            bundles
                .iter()
                .filter_map(|bundle| bundle[key].as_u64())
                .sum::<u64>()
        })
    };
    if total_of("imported") != 0 || total_of("alreadyPresent") == 0 {
        return Err(format!("a repeated import changed the vault: {repeated}"));
    }
    devices.arrived(&shared)
}

/// A bundle leaves the folder before its recording arrived, and the device's
/// newer bundle no longer names it: what arrived of it is released.
fn bundle_left_mid_transfer(
    devices: &Devices,
    interrupted: &serde_json::Value,
) -> Result<(), String> {
    let bundle = interrupted["bundles"][0]["bundle"]
        .as_str()
        .ok_or("the import named no bundle")?;
    std::fs::remove_file(bundle).map_err(super::voicenotes::err)?;
    devices.export_scope(&super::ui::other_scope()?)?;
    let released = devices.import()?;
    if released["releasedTransfers"].as_u64() != Some(1) || !pending(&released).is_empty() {
        return Err(format!("a transfer no bundle names was kept: {released}"));
    }
    Ok(())
}

fn forgetting_case(transfer: &TransferCase) -> Result<(), String> {
    let devices = Devices::new()?;
    let shared = devices.record(transfer)?;
    let export = devices.export()?;
    devices.trust(&export)?;
    let chunks = devices.chunk_files(&export)?;
    let last = chunks.last().ok_or("the asset has no chunk files")?;
    let held = std::fs::read(last).map_err(super::voicenotes::err)?;
    std::fs::remove_file(last).map_err(super::voicenotes::err)?;
    devices.import()?;
    // The first device forgets the recording while it is in transfer.
    let mut workspace = devices
        .a
        .vault
        .open_workspace_handle()
        .map_err(super::voicenotes::err)?;
    super::recognition::retain(
        &mut workspace,
        devices.a.vault.scope(),
        shared.capture,
        mneme_retention::OperationKind::Forget,
    )?;
    drop(workspace);
    let after_forget = devices.export()?;
    // The first device stops offering what it forgot...
    let directory = last.parent().ok_or("a chunk file has no directory")?;
    let is_offered = std::fs::symlink_metadata(directory).is_ok()
        || after_forget["removedAssets"]
            .as_array()
            .is_none_or(Vec::is_empty);
    if is_offered {
        return Err(format!(
            "the forgotten recording's chunks are still offered: {after_forget}"
        ));
    }
    // ...but a copy the folder synchronizes late still reaches the second.
    std::fs::create_dir_all(directory).map_err(super::voicenotes::err)?;
    std::fs::write(last, held).map_err(super::voicenotes::err)?;
    let after = devices.import()?;
    let is_refused = after["bundles"].as_array().is_some_and(|bundles| {
        bundles.iter().any(|bundle| {
            bundle["refusedAssets"]
                .as_array()
                .is_some_and(|assets| !assets.is_empty())
        })
    });
    if !is_refused || !pending(&after).is_empty() {
        return Err(format!("the forgotten recording was not refused: {after}"));
    }
    let again = devices.import()?;
    let medium = devices.medium_on_b(&shared)?;
    let is_gone = matches!(
        medium.original,
        mneme_desktop::model::media::Original::Unavailable(_)
    ) && medium.selected.is_empty();
    if !is_gone || !pending(&again).is_empty() {
        return Err(format!(
            "a forgotten recording came back as {:?}: {again}",
            medium.original
        ));
    }
    let index = devices.b.vault.index().map_err(super::voicenotes::err)?;
    let found = mneme_notes::search::run(&index, "alpha", 50)
        .map_err(mneme_notes::search::Refusal::reason)?;
    if !found.hits.is_empty() {
        return Err("the forgotten recording's text is searchable".to_owned());
    }
    Ok(())
}

/// First expose only an incomplete old transfer, then deliver a newer signed
/// snapshot before the older bundle returns. Both sources must stay exact and
/// the delayed older bundle cannot create duplicate text or regress state.
fn reordered_case(transfer: &TransferCase) -> Result<(), String> {
    let devices = Devices::new()?;
    let first = devices.record(transfer)?;
    let export = devices.export()?;
    devices.trust(&export)?;
    let chunks = devices.chunk_files(&export)?;
    let held = take_chunks(&chunks)?;
    let partial = devices.import()?;
    let path = partial["bundles"][0]["bundle"]
        .as_str()
        .ok_or("partial import named no immutable bundle")?;
    let old_bundle = std::fs::read(path).map_err(super::voicenotes::err)?;
    std::fs::remove_file(path).map_err(super::voicenotes::err)?;
    put_chunks(&chunks, &held)?;
    let second = devices.record(&TransferCase {
        title: format!("{} newer", transfer.title),
        seconds: transfer.seconds,
    })?;
    devices.export()?;
    let newer = devices.import()?;
    if !pending(&newer).is_empty() {
        return Err(format!(
            "newer snapshot did not finish both originals: {newer}"
        ));
    }
    devices.arrived(&first)?;
    devices.arrived(&second)?;
    std::fs::write(path, old_bundle).map_err(super::voicenotes::err)?;
    let reordered = devices.import()?;
    let added = reordered["bundles"]
        .as_array()
        .ok_or("late import named no bundles")?
        .iter()
        .filter_map(|bundle| bundle["imported"].as_u64())
        .sum::<u64>();
    if added != 0 || !pending(&reordered).is_empty() {
        return Err(format!(
            "delayed older bundle changed or stranded an arrived original: {reordered}"
        ));
    }
    devices.arrived(&first)?;
    devices.arrived(&second)
}

fn small_case(transfer: &TransferCase) -> Result<(), String> {
    let devices = Devices::new()?;
    let shared = devices.record(transfer)?;
    let export = devices.export()?;
    let is_inline = export["assets"].as_array().is_some_and(Vec::is_empty);
    if !is_inline {
        return Err(format!(
            "a small recording was sent beside its bundle: {export}"
        ));
    }
    devices.trust(&export)?;
    let report = devices.import()?;
    if !pending(&report).is_empty() {
        return Err(format!("a small recording waited for chunks: {report}"));
    }
    devices.arrived(&shared)?;
    later_version_skips_the_device(&devices, &export)
}

/// A bundle of a later exchange version may forget what the same device's
/// older bundles carry: none of that device's bundles is imported until this
/// one is upgraded.
fn later_version_skips_the_device(
    devices: &Devices,
    export: &serde_json::Value,
) -> Result<(), String> {
    let path = export["bundle"]
        .as_str()
        .ok_or("the export has no bundle")?;
    let document = std::fs::read_to_string(path).map_err(super::voicenotes::err)?;
    let later = document
        .replace("mneme-record-exchange-v1", "mneme-record-exchange-v9")
        .replace("mneme-record-exchange-v2", "mneme-record-exchange-v9");
    if later == document {
        return Err("the bundle names no exchange version".to_owned());
    }
    let directory = devices.folder.path().join(DEVICE_A);
    std::fs::write(directory.join("later-version.json"), later).map_err(super::voicenotes::err)?;
    let report = devices.import()?;
    let is_skipped = report["skippedDevices"] == serde_json::json!([DEVICE_A])
        && report["unsupportedBundles"]
            .as_array()
            .is_some_and(|bundles| bundles.len() == 1)
        && report["bundles"].as_array().is_some_and(Vec::is_empty);
    if !is_skipped {
        return Err(format!(
            "a device on a later version was not skipped: {report}"
        ));
    }
    Ok(())
}

/// A transfer that cannot start within the pending bound holds back no
/// transfer already started: the import offers the other recording's last
/// part after refusing the first, and that recording arrives.
fn bound_case(transfer: &TransferCase) -> Result<(), String> {
    let devices = Devices::new()?;
    devices.record(transfer)?;
    devices.record(&TransferCase {
        title: format!("{} again", transfer.title),
        seconds: transfer.seconds.saturating_add(1),
    })?;
    let export = devices.export()?;
    devices.trust(&export)?;
    // The import offers the assets in digest order: the first cannot start.
    let assets = devices.asset_chunk_files(&export)?;
    let [(blocked_digest, blocked), (_, started)] = assets.as_slice() else {
        return Err(format!("the export did not carry two assets: {export}"));
    };
    let blocked_held = take_chunks(blocked)?;
    let started_held = take_chunks(started)?;
    devices.import()?;
    let count = started.len().saturating_sub(1);
    put_chunks(
        started.get(..count).unwrap_or_default(),
        started_held.get(..count).unwrap_or_default(),
    )?;
    devices.import()?;
    let leftover = devices.leftover_at_bound(blocked_digest)?;
    put_chunks(started, &started_held)?;
    put_chunks(blocked, &blocked_held)?;
    let report = devices.import()?;
    let total = u64::try_from(blocked.len()).map_err(super::voicenotes::err)?;
    let is_held_back_alone =
        report["transferBoundReached"].as_bool() == Some(true) && pending(&report) == [(0, total)];
    if !is_held_back_alone {
        return Err(format!(
            "a transfer that could not start held back another: {report}"
        ));
    }
    std::fs::remove_file(&leftover).map_err(super::voicenotes::err)?;
    let finished = devices.import()?;
    if !pending(&finished).is_empty() {
        return Err(format!("a recording is still pending: {finished}"));
    }
    Ok(())
}
