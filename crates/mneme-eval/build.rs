fn main() -> std::io::Result<()> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock");
    println!("cargo::rerun-if-changed={path}");
    let digest = blake3::Hasher::new()
        .update_reader(std::fs::File::open(path)?)?
        .finalize();
    println!("cargo::rustc-env=MNEME_BUILD_LOCK_BLAKE3={digest}");
    Ok(())
}
