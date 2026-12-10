#![allow(unsafe_code)]

use android_activity::AndroidApp;
use jni::objects::{JObject, JValue};
use jni::refs::Global;
use jni::{JavaVM, sys};

/// Activity methods delegate to InkInput. No tool type is inferred from touch.
pub(crate) fn poll(
    app: &AndroidApp,
    surface: Option<(String, iced::Rectangle)>,
    scale: f32,
) -> Result<String, String> {
    let (session, bounds) = surface.unwrap_or_else(|| (String::new(), iced::Rectangle::default()));
    // SAFETY: AndroidApp owns these live process VM/activity references. The
    // Global cast borrows its reference instead of deleting it on scope exit.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread_for_scope(|env| -> jni::errors::Result<String> {
        let raw: sys::jobject = app.activity_as_ptr() as _;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
        let session = env.new_string(session)?;
        env.call_method(
            &*activity,
            jni::jni_str!("inkConfigure"),
            jni::jni_sig!("(Ljava/lang/String;FFFFF)V"),
            &[
                JValue::Object(&session),
                JValue::Float(bounds.x),
                JValue::Float(bounds.y),
                JValue::Float(bounds.width),
                JValue::Float(bounds.height),
                JValue::Float(scale),
            ],
        )?;
        let answer = env
            .call_method(
                &*activity,
                jni::jni_str!("inkPoll"),
                jni::jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let answer = env.cast_local::<jni::objects::JString>(answer)?;
        answer.try_to_string(env)
    })
    .map_err(|error| format!("native stylus bridge unavailable: {error}"))
}
