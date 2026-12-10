#![allow(unsafe_code)]

use android_activity::AndroidApp;
use jni::objects::{JObject, JValue};
use jni::refs::Global;
use jni::strings::JNIStr;
use jni::{JavaVM, sys};

const PACKAGE_NAME: &str = "ch.onixresearch.mneme";
const SETTINGS_ACTION: &JNIStr = jni::jni_str!("ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION");

/// Open Android's system-owned, per-app all-files access page.
///
/// This does not grant access. The user chooses in Android settings; returning
/// to the activity causes the shell to retry the configured folder path.
pub(crate) fn open_all_files_access(android_app: &AndroidApp) -> Result<(), String> {
    // SAFETY: android-activity documents this live VM pointer for JNI use; the
    // JavaVM wrapper is process-wide and the AndroidApp keeps its activity alive.
    let vm = unsafe { JavaVM::from_raw(android_app.vm_as_ptr().cast()) };
    vm.attach_current_thread_for_scope(|env| -> jni::errors::Result<()> {
        let raw_activity: sys::jobject = android_app.activity_as_ptr() as _;
        // SAFETY: android-activity guarantees this unowned global reference is
        // valid for as long as `android_app` remains alive. `Global` avoids
        // deleting the reference when the temporary cast is dropped.
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };
        let settings = env.find_class(jni::jni_str!("android/provider/Settings"))?;
        let action = env
            .get_static_field(
                &settings,
                SETTINGS_ACTION,
                jni::jni_sig!("Ljava/lang/String;"),
            )?
            .l()?;
        let intent_class = env.find_class(jni::jni_str!("android/content/Intent"))?;
        let intent = env.new_object(
            intent_class,
            jni::jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&action)],
        )?;
        let uri_class = env.find_class(jni::jni_str!("android/net/Uri"))?;
        let package_uri = env.new_string(format!("package:{PACKAGE_NAME}"))?;
        let uri = env
            .call_static_method(
                uri_class,
                jni::jni_str!("parse"),
                jni::jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[JValue::Object(&package_uri)],
            )?
            .l()?;
        env.call_method(
            &intent,
            jni::jni_str!("setData"),
            jni::jni_sig!("(Landroid/net/Uri;)Landroid/content/Intent;"),
            &[JValue::Object(&uri)],
        )?;
        env.call_method(
            &*activity,
            jni::jni_str!("startActivityForResult"),
            jni::jni_sig!("(Landroid/content/Intent;I)V"),
            &[JValue::Object(&intent), JValue::Int(0)],
        )?;
        Ok(())
    })
    .map_err(|error| format!("Android could not open storage access settings: {error}"))
}

/// Marshal one already-authorized library effect onto the activity's UI thread.
pub(crate) fn media_request(android_app: &AndroidApp, request: &str) -> Result<(), String> {
    let vm = unsafe { JavaVM::from_raw(android_app.vm_as_ptr().cast()) };
    vm.attach_current_thread_for_scope(|env| -> jni::errors::Result<()> {
        let raw: sys::jobject = android_app.activity_as_ptr() as _;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
        let json = env.new_string(request)?;
        env.call_method(
            &*activity,
            jni::jni_str!("mediaRequest"),
            jni::jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&json)],
        )?;
        Ok(())
    })
    .map_err(|error| format!("Android media request failed: {error}"))
}

pub(crate) fn media_poll(android_app: &AndroidApp) -> Result<String, String> {
    let vm = unsafe { JavaVM::from_raw(android_app.vm_as_ptr().cast()) };
    vm.attach_current_thread_for_scope(|env| -> jni::errors::Result<String> {
        let raw: sys::jobject = android_app.activity_as_ptr() as _;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
        let value = env
            .call_method(
                &*activity,
                jni::jni_str!("mediaPoll"),
                jni::jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let string = env.cast_local::<jni::objects::JString>(value)?;
        string.try_to_string(env)
    })
    .map_err(|error| format!("Android media event read failed: {error}"))
}
