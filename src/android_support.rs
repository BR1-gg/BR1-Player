//! The few things the Android app asks of the system through Java: access
//! to the music on the phone, and the on-screen keyboard.

use jni::objects::{JObject, JValue};
use winit::platform::android::activity::AndroidApp;

/// Asks for access to the phone's music, and its photos and videos (for the
/// background). Android 13 and later ask per kind (READ_MEDIA_*), older
/// versions use READ_EXTERNAL_STORAGE; each version ignores the names it does
/// not know. The prompt shows once; the library is
/// scanned again when the app comes back to the front (see `resumed`).
pub fn request_music_permission(app: &AndroidApp) {
    if let Err(err) = request(app) {
        eprintln!("could not ask for access to music: {err}");
    }
}

fn request(app: &AndroidApp) -> jni::errors::Result<()> {
    // SAFETY: both pointers come from the running activity and stay valid
    // for the life of the app; neither wrapper frees what it points at.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };

    let names = [
        "android.permission.READ_MEDIA_AUDIO",
        "android.permission.READ_MEDIA_IMAGES",
        "android.permission.READ_MEDIA_VIDEO",
        "android.permission.READ_EXTERNAL_STORAGE",
    ];
    let string_class = env.find_class("java/lang/String")?;
    let array = env.new_object_array(names.len() as i32, &string_class, JObject::null())?;
    for (index, name) in names.iter().enumerate() {
        let value = env.new_string(name)?;
        env.set_object_array_element(&array, index as i32, value)?;
    }
    env.call_method(
        &activity,
        "requestPermissions",
        "([Ljava/lang/String;I)V",
        &[JValue::Object(&array), JValue::Int(1)],
    )?;
    Ok(())
}

/// Shows the on-screen keyboard while a text field (search) has focus and
/// hides it after. `shown` remembers the last state, so it is only asked
/// when that changes.
pub fn sync_soft_keyboard(app: &AndroidApp, wants_text: bool, shown: &mut bool) {
    if wants_text == *shown {
        return;
    }
    if wants_text {
        app.show_soft_input(true);
    } else {
        app.hide_soft_input(false);
    }
    *shown = wants_text;
}

/// Heights in pixels of the status bar (top) and the navigation bar
/// (bottom). The app's theme makes both translucent, so the app draws under
/// them and keeps its UI clear by these amounts (zero when unknown).
pub fn system_bar_heights(app: &AndroidApp) -> (f32, f32) {
    match bar_heights(app) {
        Ok((top, bottom)) => (top as f32, bottom as f32),
        Err(err) => {
            eprintln!("could not read the system bar heights: {err}");
            // A typical status bar, so the clock never covers the top bar.
            (24.0 * 2.75, 0.0)
        }
    }
}

fn bar_heights(app: &AndroidApp) -> jni::errors::Result<(i32, i32)> {
    // SAFETY: as in `request`.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let resources = env
        .call_method(&activity, "getResources", "()Landroid/content/res/Resources;", &[])?
        .l()?;

    let mut dimension = |name: &str| -> jni::errors::Result<i32> {
        let name = env.new_string(name)?;
        let kind = env.new_string("dimen")?;
        let package = env.new_string("android")?;
        let id = env
            .call_method(
                &resources,
                "getIdentifier",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
                &[JValue::Object(&name), JValue::Object(&kind), JValue::Object(&package)],
            )?
            .i()?;
        if id == 0 {
            return Ok(0);
        }
        env.call_method(&resources, "getDimensionPixelSize", "(I)I", &[JValue::Int(id)])?
            .i()
    };
    Ok((dimension("status_bar_height")?, dimension("navigation_bar_height")?))
}
