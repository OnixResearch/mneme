//! Tag extraction keeps at most `NOTE_TAG_LIMIT` tags in memory however many a
//! note lists, so one hostile note cannot make the vault index allocate per tag.
//! It still finds where the front matter ends, so the first tags are kept and
//! no front-matter value is read as prose, and once prose fills the list it
//! looks no further, so inline code after the last tag kept costs nothing.
//! A flow list stops reading items at the one that fills the list, so a huge
//! item after it on the same line is never copied, and a block list stops at
//! the item that fills it, so a huge item on the line after is never copied.
//!
//! Peak resident memory (`VmHWM`) is process-wide and never falls, so a peak
//! one note shape reaches would hide what another allocates. The test runs
//! each shape in a fresh child process of this binary, measured from that
//! process's own baseline.
#![cfg(target_os = "linux")]

use std::fmt::Write as _;

use mneme_notes::Format;
use mneme_notes::linking::tags::{NOTE_TAG_LIMIT, of_source};

/// The environment variable naming the note shape a child process measures.
const SHAPE: &str = "MNEME_TAG_SCAN_SHAPE";
/// The test a child process runs.
const CHILD: &str = "one_list_shape_is_scanned_in_bounded_memory";
/// The note shapes a child process measures: a front matter flow list, a
/// front matter block list, prose that fills the list before a long line of
/// backtick runs, a flow line that fills the list before one huge item, and
/// a block list whose item after the one that fills it is huge.
const SHAPES: [&str; 5] = ["flow", "block", "suffix", "saturated", "saturated-block"];
/// The bytes of the item after the full list in the saturated shapes.
const HUGE_ITEM: usize = 10 * 1024 * 1024;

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

/// A note whose first prose line holds `NOTE_TAG_LIMIT` tags, then `runs`
/// backtick runs of three lengths that pair with one another, then one more
/// tag. Pairing every run up front would allocate per run.
fn suffix_note(runs: usize) -> String {
    let mut source = String::with_capacity(32 * 1024 * 1024);
    for index in 0..NOTE_TAG_LIMIT {
        source.push_str(&format!("#t{index} "));
    }
    for _ in 0..runs / 3 {
        source.push_str("` `` ``` ");
    }
    source.push_str("#late\n");
    source
}

/// A note whose front matter flow list holds `NOTE_TAG_LIMIT` short tags and
/// then, on the same line, one alphabetic item of [`HUGE_ITEM`] bytes, which
/// would be a tag were the list not full. The source is built at its exact
/// size so no freed allocation hides what extraction adds to the peak.
fn saturated_note() -> String {
    let names: Vec<String> = (0..NOTE_TAG_LIMIT)
        .map(|index| format!("t{index}"))
        .collect();
    let head = format!("---\ntags: [{}, ", names.join(", "));
    let tail = "]\n---\nbody #prose\n";
    let mut source = String::with_capacity(head.len() + HUGE_ITEM + tail.len());
    source.push_str(&head);
    source.extend(std::iter::repeat_n('a', HUGE_ITEM));
    source.push_str(tail);
    source
}

/// A note whose front matter block list holds `NOTE_TAG_LIMIT` short items
/// and then one alphabetic item of [`HUGE_ITEM`] bytes, which would be a tag
/// were the list not full. Built at its exact size, as [`saturated_note`] is.
fn saturated_block_note() -> String {
    let items: String = (0..NOTE_TAG_LIMIT)
        .map(|index| format!("  - t{index}\n"))
        .collect();
    let head = format!("---\ntags:\n{items}  - ");
    let tail = "\n---\nbody #prose\n";
    let mut source = String::with_capacity(
        head.len()
            .saturating_add(HUGE_ITEM)
            .saturating_add(tail.len()),
    );
    source.push_str(&head);
    source.extend(std::iter::repeat_n('a', HUGE_ITEM));
    source.push_str(tail);
    source
}

/// Run in a child process by [`each_list_shape_is_scanned_in_bounded_memory`]:
/// extract the tags of the note shape `MNEME_TAG_SCAN_SHAPE` names.
#[test]
#[ignore = "run in a fresh process by each_list_shape_is_scanned_in_bounded_memory"]
fn one_list_shape_is_scanned_in_bounded_memory() -> Result<(), String> {
    const LISTED: usize = 2_000_000;
    // Holding every listed tag, or a range per backtick run, would take well
    // over 16 MiB; a bounded scan holds NOTE_TAG_LIMIT tags whatever the note
    // holds. Copying the huge item after a full list would take 10 MiB; a
    // scan that stops at the full list copies none of it.
    const ALLOWED_GROWTH_KIB: u64 = 16 * 1024;
    const SATURATED_GROWTH_KIB: u64 = 2 * 1024;
    let shape = std::env::var(SHAPE).map_err(|error| format!("{SHAPE}: {error}"))?;
    let source = match shape.as_str() {
        "flow" => note(LISTED, true)?,
        "block" => note(LISTED, false)?,
        "suffix" => suffix_note(LISTED),
        "saturated" => saturated_note(),
        "saturated-block" => saturated_block_note(),
        other => return Err(format!("{SHAPE} must be one of {SHAPES:?}, not {other:?}")),
    };
    let allowed = if shape.starts_with("saturated") {
        SATURATED_GROWTH_KIB
    } else {
        ALLOWED_GROWTH_KIB
    };
    let expected: Vec<String> = (0..NOTE_TAG_LIMIT)
        .map(|index| format!("t{index}"))
        .collect();

    let before = peak_resident_kib()?;
    let tags = of_source(&source, Format::Markdown);
    let grown = peak_resident_kib()?.saturating_sub(before);

    assert_eq!(tags, expected, "shape: {shape}");
    assert!(
        grown <= allowed,
        "extracting tags grew peak memory by {grown} KiB, over {allowed} KiB (shape: {shape})"
    );
    Ok(())
}

#[test]
fn each_list_shape_is_scanned_in_bounded_memory() -> Result<(), String> {
    let binary = std::env::current_exe().map_err(|error| error.to_string())?;
    for shape in SHAPES {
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
            output.status.success(),
            "the {shape} child failed ({}):\n{stdout}\n{stderr}",
            output.status
        );
        assert!(
            stdout.contains("1 passed"),
            "the {shape} child ran no measurement:\n{stdout}\n{stderr}"
        );
    }
    Ok(())
}
