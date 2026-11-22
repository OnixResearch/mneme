#![forbid(unsafe_code)]

#[cfg(not(target_os = "android"))]
mod desktop;

#[cfg(not(target_os = "android"))]
pub use desktop::run;

pub mod ink;
pub mod mobile;
