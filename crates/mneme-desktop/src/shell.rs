#![forbid(unsafe_code)]

#[cfg(not(target_os = "android"))]
mod desktop;

#[cfg(not(target_os = "android"))]
pub use desktop::run_desktop;

pub mod mobile;
