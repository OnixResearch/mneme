#![deny(unsafe_code)]

pub mod bridge;
pub mod touch;

#[cfg(target_os = "android")]
mod entry;
#[cfg(target_os = "android")]
mod ink_bridge;
#[cfg(target_os = "android")]
mod platform;
#[cfg(target_os = "android")]
mod render;
#[cfg(target_os = "android")]
mod state;
