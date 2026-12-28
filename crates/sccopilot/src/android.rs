//! The Android app: `android_main` (started by the system's NativeActivity, no Java of ours)
//! and the few things only Android can tell or do.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;

use jni::objects::{JObject, JString};
use jni::refs::Global;
use jni::{jni_sig, jni_str};
use winit::platform::android::activity::{AndroidApp, WindowManagerFlags, ndk_sys};

static APP: OnceLock<AndroidApp> = OnceLock::new();

unsafe extern "C" {
    /// android-activity's entry point.
    fn ANativeActivity_onCreate(
        activity: *mut ndk_sys::ANativeActivity,
        saved: *const c_void,
        saved_size: usize,
    );
}

/// The entry point the manifest names: android-activity's, but a destroyed activity ends the
/// process. winit never leaves its loop then, and Android would wait for it on the main thread
/// ("ScCoPilot isn't responding"); nor can a second loop start in the same process. Nothing is
/// lost: settings are saved when they change.
#[unsafe(no_mangle)]
unsafe extern "C" fn sccopilot_on_create(
    activity: *mut ndk_sys::ANativeActivity,
    saved: *const c_void,
    saved_size: usize,
) {
    unsafe extern "C" fn on_destroy(_: *mut ndk_sys::ANativeActivity) {
        // SAFETY: ends the process at once, without exit handlers racing the other threads.
        unsafe { libc::_exit(0) }
    }
    // SAFETY: called by NativeActivity on the main thread with a valid activity, whose
    // callbacks are only read by that thread.
    unsafe {
        ANativeActivity_onCreate(activity, saved, saved_size);
        (*(*activity).callbacks).onDestroy = Some(on_destroy);
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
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

/// The spoken warnings through an `AudioTrack` that holds the whole clip.
pub struct Player(Option<Global<JObject<'static>>>);

impl Player {
    pub fn new() -> Self {
        Self(None)
    }

    /// The player's own clips are a desktop thing.
    pub fn file(&mut self, _path: &std::path::Path) -> bool {
        false
    }

    /// Starts a clip over the one before.
    pub fn clip(&mut self, wav: &'static [u8]) -> bool {
        // android.media: STREAM_MUSIC (the volume keys set it), CHANNEL_OUT_MONO,
        // ENCODING_PCM_16BIT, MODE_STATIC.
        const MUSIC: i32 = 3;
        const MONO: i32 = 4;
        const PCM_16: i32 = 2;
        const STATIC: i32 = 1;
        let (Some(app), Some((rate, data))) = (APP.get(), crate::voice::pcm(wav)) else {
            return false;
        };
        let before = self.0.take();
        self.0 = with_activity(app, |env, _| {
            if let Some(old) = before {
                env.call_method(&old, jni_str!("release"), jni_sig!("()V"), &[])?;
            }
            let bytes = env.byte_array_from_slice(data)?;
            let len = data.len() as i32;
            let track = env.new_object(
                jni_str!("android/media/AudioTrack"),
                jni_sig!("(IIIIII)V"),
                &[
                    MUSIC.into(),
                    (rate as i32).into(),
                    MONO.into(),
                    PCM_16.into(),
                    len.into(),
                    STATIC.into(),
                ],
            )?;
            env.call_method(
                &track,
                jni_str!("write"),
                jni_sig!("([BII)I"),
                &[(&bytes).into(), 0.into(), len.into()],
            )?;
            env.call_method(&track, jni_str!("play"), jni_sig!("()V"), &[])?;
            env.new_global_ref(&track)
        });
        self.0.is_some()
    }
}
