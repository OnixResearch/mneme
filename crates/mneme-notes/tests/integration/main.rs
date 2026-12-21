#![forbid(unsafe_code)]

mod catalog_delta;
mod epistemics;
mod markdown_fences;
#[cfg(target_os = "linux")]
mod tag_scan_bounds;
mod threeway_merge;
