#![forbid(unsafe_code)]

#[cfg(not(target_os = "android"))]
mod desktop;

#[cfg(not(target_os = "android"))]
pub use desktop::{accessibility, run};

pub mod ink;
pub mod mobile;
