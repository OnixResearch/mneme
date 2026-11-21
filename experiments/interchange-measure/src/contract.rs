//! The live decision-workspace contract, compiled from application source.
//!
//! These `#[path]` includes name the exact files in
//! `crates/mneme-desktop/src/model/research`. The fixture is therefore decoded
//! and validated by the same types the application ships at this revision, not
//! by a hand-maintained copy. `native` is extracted at build time because the
//! full file also defines Vault-only worker commands.

#[path = "../../../crates/mneme-desktop/src/model/research/passage.rs"]
pub mod passage;

pub mod native {
    include!(concat!(env!("OUT_DIR"), "/native_contract.rs"));
}

#[path = "../../../crates/mneme-desktop/src/model/research/types.rs"]
pub mod types;
