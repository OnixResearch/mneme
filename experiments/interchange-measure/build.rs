//! Compile the live application contract instead of a rewritten copy.
//!
//! `types.rs` and `passage.rs` are included verbatim from the application tree
//! by `src/contract.rs`. `native.rs` also contains Vault-only worker code that
//! cannot compile without the desktop shell, so this script extracts only the
//! `Adr` type and its `validate` implementation, stopping before `receipt`.
//! A moved marker or renamed type fails the build rather than silently
//! measuring a stale contract.

fn fail(message: &str) -> ! {
    eprintln!("interchange-measure build: {message}");
    std::process::exit(1);
}

fn source_path(relative: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn main() {
    for relative in [
        "../../crates/mneme-desktop/src/model/research/types.rs",
        "../../crates/mneme-desktop/src/model/research/passage.rs",
    ] {
        println!(
            "cargo:rerun-if-changed={}",
            source_path(relative).display()
        );
    }
    let native = source_path("../../crates/mneme-desktop/src/model/research/native.rs");
    println!("cargo:rerun-if-changed={}", native.display());
    let text = match std::fs::read_to_string(&native) {
        Ok(text) => text,
        Err(error) => fail(&format!("cannot read {}: {error}", native.display())),
    };
    let start = match text.find("use serde::") {
        Some(index) => index,
        None => fail("native.rs has no serde import marker"),
    };
    let end = match text.find("\npub fn receipt(") {
        Some(index) => index,
        None => fail("native.rs has no receipt marker"),
    };
    let extracted = match text.get(start..end) {
        Some(extracted) if end > start => extracted,
        _ => fail("native.rs markers are out of order"),
    };
    let extracted = trim_trailing_attributes(extracted);
    if !extracted.contains("pub struct Adr") || !extracted.contains("impl Adr") {
        fail("the extracted native source no longer defines Adr and its validation");
    }
    let out_dir = match std::env::var("OUT_DIR") {
        Ok(value) => value,
        Err(error) => fail(&format!("OUT_DIR is unavailable: {error}")),
    };
    let destination = std::path::Path::new(&out_dir).join("native_contract.rs");
    if let Err(error) = std::fs::write(&destination, extracted) {
        fail(&format!("cannot write {}: {error}", destination.display()));
    }
}

/// The cut before `receipt` can leave its doc comment or attributes dangling.
fn trim_trailing_attributes(mut extracted: &str) -> &str {
    loop {
        let trimmed = extracted.trim_end();
        let Some(line_start) = trimmed.rfind('\n') else {
            return trimmed;
        };
        let last = &trimmed[line_start + 1..];
        let last = last.trim_start();
        if last.starts_with("///") || last.starts_with("#[") {
            extracted = &trimmed[..line_start];
            continue;
        }
        return trimmed;
    }
}
