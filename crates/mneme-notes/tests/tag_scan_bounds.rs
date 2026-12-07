//! Tag extraction keeps at most `NOTE_TAG_LIMIT` tags in memory however many a
//! note lists, so one hostile note cannot make the vault index allocate per tag.
//! It still finds where the front matter ends, so the first tags are kept and
//! no front-matter value is read as prose.
//! Peak resident memory is process-wide, so this binary holds a single test.
#![cfg(target_os = "linux")]
#![allow(clippy::expect_used)] // the test fails loudly on a malformed /proc entry

use std::fmt::Write as _;

use mneme_notes::Format;
use mneme_notes::linking::tags::{NOTE_TAG_LIMIT, of_source};

/// This process's peak resident set size, in KiB (`VmHWM`).
fn peak_resident_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("read /proc/self/status");
    let value = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .expect("VmHWM line");
    value
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .expect("VmHWM in kB")
}

#[test]
fn a_front_matter_listing_millions_of_tags_is_scanned_in_bounded_memory() {
    const LISTED: usize = 2_000_000;
    // Holding every listed tag would take well over 100 MiB; a bounded scan
    // holds NOTE_TAG_LIMIT tags whatever the note lists.
    const ALLOWED_GROWTH_KIB: u64 = 16 * 1024;
    let expected: Vec<String> = (0..NOTE_TAG_LIMIT)
        .map(|index| format!("t{index}"))
        .collect();
    for is_flow in [false, true] {
        let mut source = String::with_capacity(32 * 1024 * 1024);
        source.push_str(if is_flow {
            "---\ntags: ["
        } else {
            "---\ntags:\n"
        });
        for index in 0..LISTED {
            if is_flow {
                write!(source, "t{index}, ").expect("write to a String");
            } else {
                writeln!(source, "  - t{index}").expect("write to a String");
            }
        }
        source.push_str(if is_flow { "]\n" } else { "" });
        source.push_str("title: Notes on #launch\n---\nbody #prose\n");

        let before = peak_resident_kib();
        let tags = of_source(&source, Format::Markdown);
        let grown = peak_resident_kib().saturating_sub(before);

        assert_eq!(tags, expected, "flow list: {is_flow}");
        assert!(
            grown <= ALLOWED_GROWTH_KIB,
            "extracting tags grew peak memory by {grown} KiB for {LISTED} listed tags (flow list: {is_flow})"
        );
    }
}
