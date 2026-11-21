    for relative in [
        "../../crates/mneme-desktop/src/model/research/types.rs",
        "../../crates/mneme-desktop/src/model/research/passage.rs",
    ] {
        println!(
            "cargo:rerun-if-changed={}",
            source_path(relative).display()
        );
    }
    let extracted = trim_trailing_attributes(extracted);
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
