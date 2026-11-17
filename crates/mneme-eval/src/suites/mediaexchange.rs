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
                &self.scope.to_string(),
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
        let target = mneme_notes::linking::media::target(
            mneme_notes::linking::media::Medium::Audio,
            imported.capture,
        );
        let title = &imported.title;
        let note_on_b = self
            .b
            .vault
            .create_note_from_source(
                title,
                mneme_notes::Format::Markdown,
                &format!("# {title}\n\n![{title}]({target})\n"),
            )
            .map_err(super::voicenotes::err)?;
        Ok(Shared {
            capture: imported.capture,
            bytes,
            passages,
            note_on_b,
        })
    }

    /// The chunk files of an exported asset, in order.
    fn chunk_files(&self, export: &serde_json::Value) -> Result<Vec<std::path::PathBuf>, String> {
        let [asset] = export["assets"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        else {
            return Err(format!("the export did not carry one asset: {export}"));
        };
        let digest = asset["digest"].as_str().ok_or("the asset has no digest")?;
        let count = asset["chunks"].as_u64().ok_or("the asset has no chunks")?;
        let directory = self
            .folder
            .path()
            .join(DEVICE_A)
            .join("assets")
            .join(digest);
        Ok((0..count)
            .map(|index| directory.join(format!("{index}.chunk")))
            .collect())
    }

    /// Fill the second device's pending transfers to their bound with a
    /// sparse leftover beside the first device's transfer, and return it.
    fn leftover_at_bound(&self) -> Result<std::path::PathBuf, String> {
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
        // Under the trusted device's directory, so no import releases it.
        let leftover = owner.path().join("0".repeat(64));
        std::fs::create_dir(&leftover).map_err(super::voicenotes::err)?;
        std::fs::File::create(leftover.join("0.chunk"))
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
    let last = chunks.last().ok_or("the asset has no chunk files")?;
    if total < 2 {
        return Err(format!(
            "a {} s recording was not cut into chunks",
            transfer.seconds
        ));
    }
    // The last chunk has not been synchronized yet.
    let held = std::fs::read(last).map_err(super::voicenotes::err)?;
    std::fs::remove_file(last).map_err(super::voicenotes::err)?;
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
    // At the pending bound an import keeps nothing more, says so, and still
    // imports; the next one continues once there is room.
    let leftover = devices.leftover_at_bound()?;
    std::fs::write(last, held).map_err(super::voicenotes::err)?;
    let bounded = devices.import()?;
    let is_bounded = bounded["transferBoundReached"].as_bool() == Some(true)
        && pending(&bounded).contains(&(u64::from(total).saturating_sub(1), u64::from(total)));
    if !is_bounded {
        return Err(format!("the pending bound was not reported: {bounded}"));
    }
    std::fs::remove_dir_all(&leftover).map_err(super::voicenotes::err)?;
    let second = devices.import()?;
    if !pending(&second).is_empty() {
        return Err(format!("the recording is still pending: {second}"));
    }
    devices.arrived(&shared)?;
    other_scope_stays_unnamed(transfer)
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
    let bundle = &repeated["bundles"][0];
    if bundle["imported"].as_u64() != Some(0) || bundle["alreadyPresent"].as_u64() == Some(0) {
        return Err(format!("a repeated import changed the vault: {repeated}"));
    }
    devices.arrived(&shared)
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
    devices.arrived(&shared)
}
