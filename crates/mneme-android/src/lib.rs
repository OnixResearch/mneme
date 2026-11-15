#![cfg(target_os = "android")]

mod render;
mod state;

use android_activity::AndroidApp;

#[unsafe(no_mangle)]
pub fn android_main(android_app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );
    if let Err(error) = render::run(android_app) {
        log::error!("Mneme Android shell stopped: {error}");
    }
}
