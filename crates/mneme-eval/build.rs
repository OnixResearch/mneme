use sha2::Digest as _;

fn main() -> std::io::Result<()> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock");
    println!("cargo::rerun-if-changed={path}");
    let mut digest = sha2::Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut digest)?;
    println!(
        "cargo::rustc-env=MNEME_BUILD_LOCK_SHA256={:x}",
        digest.finalize()
    );
    Ok(())
}
