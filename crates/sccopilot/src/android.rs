//! The Android app: `android_main` (started by the system's NativeActivity, no Java of ours)
//! and the few things only Android can tell or do.

use std::path::PathBuf;
use std::sync::OnceLock;

use jni::objects::{JObject, JString};
use jni::{jni_sig, jni_str};
use winit::platform::android::activity::{AndroidApp, WindowManagerFlags};

static APP: OnceLock<AndroidApp> = OnceLock::new();

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    // The activity may be made again in the same process: the first one's paths stay right.
    let _ = APP.set(app.clone());
    // A dashboard beside the game: the screen stays on.
    app.set_window_flags(
        WindowManagerFlags::KEEP_SCREEN_ON,
        WindowManagerFlags::empty(),
    );
    immersive(&app);
    let settings = crate::settings::load();
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    let _ = eframe::run_native(
        crate::APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(crate::app::CoPilot::new(cc, settings)))),
    );
}

/// The app's private folder.
pub fn data_dir() -> Option<PathBuf> {
    APP.get()?.internal_data_path()
}

pub fn language() -> Option<String> {
    APP.get()?.config().language()
}

/// Whether the screen is a phone's: its shorter side under 600 dp, as Android tells them apart.
pub fn phone() -> bool {
    APP.get()
        .and_then(|a| a.config().smallest_screen_width_dp())
        .is_some_and(|dp| dp < 600)
}

/// Runs `f` with the activity on this thread; errors only lose what was asked for.
fn with_activity<T>(
    app: &AndroidApp,
    f: impl FnOnce(&mut jni::Env, &JObject) -> jni::errors::Result<T>,
) -> Option<T> {
    // SAFETY: the VM pointer is valid for the life of the process.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| -> jni::errors::Result<T> {
        let raw: jni::sys::jobject = app.activity_as_ptr().cast();
        // SAFETY: a global reference that android-activity keeps while the app runs; only
        // borrowed here.
        let activity = unsafe { env.as_cast_raw::<jni::refs::Global<JObject>>(&raw)? };
        let r = f(env, activity.as_ref());
        // A pending Java exception would end the app at the next call.
        if r.is_err() {
            env.exception_clear();
        }
        r
    })
    .ok()
}

/// Hides the status and navigation bars (a swipe from the edge shows them for a moment).
fn immersive(app: &AndroidApp) {
    // LAYOUT_STABLE, LAYOUT_HIDE_NAVIGATION, LAYOUT_FULLSCREEN, HIDE_NAVIGATION, FULLSCREEN,
    // IMMERSIVE_STICKY.
    const FLAGS: i32 = 0x100 | 0x200 | 0x400 | 0x2 | 0x4 | 0x1000;
    let own = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        with_activity(&own, |env, activity| {
            let window = env
                .call_method(
                    activity,
                    jni_str!("getWindow"),
                    jni_sig!("()Landroid/view/Window;"),
                    &[],
                )?
                .l()?;
            let view = env
                .call_method(
                    &window,
                    jni_str!("getDecorView"),
                    jni_sig!("()Landroid/view/View;"),
                    &[],
                )?
                .l()?;
            env.call_method(
                &view,
                jni_str!("setSystemUiVisibility"),
                jni_sig!("(I)V"),
                &[FLAGS.into()],
            )?;
            Ok(())
        });
    }));
}

/// The device's model ("Pixel 7"), so the player knows whose request ScMon shows.
pub fn device() -> Option<String> {
    with_activity(APP.get()?, |env, _| {
        let model = env
            .get_static_field(
                jni_str!("android/os/Build"),
                jni_str!("MODEL"),
                jni_sig!("Ljava/lang/String;"),
            )?
            .l()?;
        let model = env.cast_local::<JString>(model)?;
        model.try_to_string(env)
    })
}
