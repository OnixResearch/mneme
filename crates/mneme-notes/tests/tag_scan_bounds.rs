//! Tag extraction keeps at most `NOTE_TAG_LIMIT` tags in memory however many a
//! note lists, so one hostile note cannot make the vault index allocate per tag.
//! It still finds where the front matter ends, so the first tags are kept and
//! no front-matter value is read as prose.
//!
//! Peak resident memory (`VmHWM`) is process-wide and never falls, so a peak
//! one list shape reaches would hide what another allocates. The test runs
//! each shape in a fresh child process of this binary, measured from that
//! process's own baseline.
#![cfg(target_os = "linux")]

use std::fmt::Write as _;

use mneme_notes::Format;
use mneme_notes::linking::tags::{NOTE_TAG_LIMIT, of_source};

/// The environment variable naming the list shape a child process measures.
const SHAPE: &str = "MNEME_TAG_SCAN_SHAPE";
/// The test a child process runs.
const CHILD: &str = "one_list_shape_is_scanned_in_bounded_memory";

/// This process's peak resident set size, in KiB.
fn peak_resident_kib() -> Result<u64, String> {
    let status = std::fs::read_to_string("/proc/self/status")
        .map_err(|error| format!("read /proc/self/status: {error}"))?;
    let value = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .ok_or("no VmHWM line in /proc/self/status")?;
    value
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .map_err(|error| format!("VmHWM {value:?}: {error}"))
}

/// A note listing `listed` tags in front matter, as a flow list or a block
/// list, then more metadata and a prose tag.
fn note(listed: usize, is_flow: bool) -> Result<String, String> {
    let mut source = String::with_capacity(32 * 1024 * 1024);
    source.push_str(if is_flow {
        "---\ntags: ["
    } else {
        "---\ntags:\n"
    });
    for index in 0..listed {
        let written = if is_flow {
            write!(source, "t{index}, ")
        } else {
            writeln!(source, "  - t{index}")
        };
        written.map_err(|error| error.to_string())?;
    }
    source.push_str(if is_flow { "]\n" } else { "" });
    source.push_str("title: Notes on #launch\n---\nbody #prose\n");
    Ok(source)
}

/// Run in a child process by [`each_list_shape_is_scanned_in_bounded_memory`]:
/// extract the tags of the shape `MNEME_TAG_SCAN_SHAPE` names.
#[test]
#[ignore = "run in a fresh process by each_list_shape_is_scanned_in_bounded_memory"]
fn one_list_shape_is_scanned_in_bounded_memory() -> Result<(), String> {
    const LISTED: usize = 2_000_000;
    // Holding every listed tag would take well over 100 MiB; a bounded scan
    // holds NOTE_TAG_LIMIT tags whatever the note lists.
    const ALLOWED_GROWTH_KIB: u64 = 16 * 1024;
    let is_flow = match std::env::var(SHAPE).as_deref() {
        Ok("flow") => true,
        Ok("block") => false,
        other => return Err(format!("{SHAPE} must be flow or block, not {other:?}")),
    };
    let expected: Vec<String> = (0..NOTE_TAG_LIMIT)
        .map(|index| format!("t{index}"))
        .collect();
    let source = note(LISTED, is_flow)?;

    let before = peak_resident_kib()?;
    let tags = of_source(&source, Format::Markdown);
    let grown = peak_resident_kib()?.saturating_sub(before);

    assert_eq!(tags, expected, "flow list: {is_flow}");
    assert!(
        grown <= ALLOWED_GROWTH_KIB,
        "extracting tags grew peak memory by {grown} KiB for {LISTED} listed tags (flow list: {is_flow})"
    );
    Ok(())
}

#[test]
fn each_list_shape_is_scanned_in_bounded_memory() -> Result<(), String> {
    let binary = std::env::current_exe().map_err(|error| error.to_string())?;
    for shape in ["flow", "block"] {
        let output = std::process::Command::new(&binary)
            .args([
                CHILD,
                "--exact",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(SHAPE, shape)
            .output()
            .map_err(|error| format!("run {}: {error}", binary.display()))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "the {shape} list child failed ({}):\n{stdout}\n{stderr}",
            output.status
        );
    }
    Ok(())
}
