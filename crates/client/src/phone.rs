//! What a phone itself is asked for: a line written with its own keyboard, its language, a place
//! to keep things. In the browser the page does it; in the Android app, the activity
//! (`android/app/src/main/java/org/jokogames/mmo/MainActivity.java`).

/// Has a line written, `text` at first. The answer comes by [`written`].
#[cfg(target_arch = "wasm32")]
pub fn ask(title: &str, text: &str, _longest: usize) {
    let answer = web_sys::window()
        .and_then(|w| w.prompt_with_message_and_default(title, text).ok())
        .flatten();
    if let Ok(mut kept) = ANSWER.lock() {
        *kept = answer;
    }
}

#[cfg(target_arch = "wasm32")]
static ANSWER: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(target_arch = "wasm32")]
pub fn written() -> Option<String> {
    ANSWER.lock().ok()?.take()
}

// (With a touch screen on a computer, its keyboard is there.)
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub fn ask(_title: &str, _text: &str, _longest: usize) {}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub fn written() -> Option<String> {
    None
}

/// Whether [`ask`] does something here.
pub const WRITES: bool = cfg!(any(target_arch = "wasm32", target_os = "android"));

#[cfg(target_os = "android")]
pub use android::*;

#[cfg(target_os = "android")]
mod android {
    use bevy::android::ANDROID_APP;
    use jni::objects::{JObject, JString, JValue};
    use jni::{JNIEnv, JavaVM};

    pub fn ask(title: &str, text: &str, longest: usize) {
        with_activity(|env, activity| {
            let title = JObject::from(env.new_string(title)?);
            let text = JObject::from(env.new_string(text)?);
            let given = [
                JValue::Object(&title),
                JValue::Object(&text),
                JValue::Int(longest as i32),
            ];
            let kind = "(Ljava/lang/String;Ljava/lang/String;I)V";
            env.call_method(activity, "askText", kind, &given)?;
            Ok(())
        });
    }

    pub fn written() -> Option<String> {
        said("takeText")
    }

    /// The phone's language, such as `fr-FR`.
    pub fn language() -> Option<String> {
        said("language")
    }

    /// Where the app keeps its own files.
    pub fn files() -> Option<std::path::PathBuf> {
        ANDROID_APP.get()?.internal_data_path()
    }

    /// What a method of the activity answers, in a string or not at all.
    fn said(method: &str) -> Option<String> {
        with_activity(|env, activity| {
            let answer = env
                .call_method(activity, method, "()Ljava/lang/String;", &[])?
                .l()?;
            if answer.is_null() {
                return Ok(None);
            }
            let answer = JString::from(answer);
            Ok(Some(env.get_string(&answer)?.into()))
        })
        .flatten()
    }

    fn with_activity<T>(
        call: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>,
    ) -> Option<T> {
        let app = ANDROID_APP.get()?;
        // SAFETY: the activity's glue gives the process's Java VM, which lives as long as it does.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
        let mut env = vm.attach_current_thread_permanently().ok()?;
        // SAFETY: a global reference the glue holds for as long as the app runs; dropping a
        // `JObject` releases nothing.
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        // (The strings made here are let go of with their frame: the thread never ends.)
        let answer = env.with_local_frame(8, |env| call(env, &activity));
        if answer.is_err() {
            let _ = env.exception_clear();
        }
        answer.ok()
    }
}
