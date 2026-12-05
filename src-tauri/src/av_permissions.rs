//! Camera and microphone permission, asked for at the moment they are used.
//!
//! Only Android needs anything here. iOS prompts on its own the first time
//! AVFoundation opens a device, and desktop platforms either do the same or
//! have no runtime permission model. On Android the native A/V pipeline —
//! cpal for the mic, the NDK Camera2 API for video — bypasses the WebView's
//! `getUserMedia` permission handler, so nothing would ever ask, and a denied
//! microphone used to abort the process from inside cpal. The app used to
//! request both at launch to avoid that; this asks at first use instead and
//! refuses cleanly on no.
//!
//! The Kotlin half lives in `gen/android/.../MainActivity.kt`: two static
//! methods, reached through the app's class loader because `ndk_context`
//! holds the Application and `FindClass` from a Rust thread cannot see app
//! classes.

/// Make sure camera and microphone may be opened, prompting if needed.
///
/// Resolves once the user has answered. `Err` carries a message fit for the
/// session-start error path.
#[cfg(not(target_os = "android"))]
pub async fn ensure(_camera: bool, _microphone: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "android")]
pub async fn ensure(camera: bool, microphone: bool) -> Result<(), String> {
    use std::time::Duration;

    const GRANTED: i32 = 1;
    const PENDING: i32 = 0;
    /// Long enough to read the dialog; a user who walks away gets a clean
    /// error rather than a session that opens minutes later.
    const WAIT: Duration = Duration::from_secs(120);
    const POLL: Duration = Duration::from_millis(200);

    let mask = i32::from(camera) | (i32::from(microphone) << 1);
    if mask == 0 || jni::state(mask)? == GRANTED {
        return Ok(());
    }
    jni::request(mask)?;
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        tokio::time::sleep(POLL).await;
        match jni::state(mask)? {
            GRANTED => return Ok(()),
            PENDING if tokio::time::Instant::now() < deadline => continue,
            PENDING => {
                return Err("timed out waiting for the camera and microphone permission".into())
            }
            _ => {
                return Err(
                    "Access to the selected device is needed for this call. \
                            Allow the selected device for Alexandria in Android's app settings and try again."
                        .into(),
                )
            }
        }
    }
}

/// Shared JNI plumbing for reaching `MainActivity` statics from Rust.
/// Also used by `sentinel::display_topology`.
#[cfg(target_os = "android")]
pub(crate) mod jni {
    use jni::objects::{JClass, JObject, JValue};

    const ACTIVITY: &str = "org.alexandria.node.MainActivity";

    pub(crate) fn local_ref_from_global<'local>(
        env: &::jni::JNIEnv<'local>,
        global: ::jni::sys::jobject,
    ) -> ::jni::errors::Result<JObject<'local>> {
        if global.is_null() {
            return Err(::jni::errors::Error::NullPtr("Android application context"));
        }
        let interface = env.get_native_interface();
        if interface.is_null() {
            return Err(::jni::errors::Error::NullPtr("JNIEnv"));
        }
        // SAFETY: `interface` belongs to the attached current thread and
        // `global` is the process-lifetime NewGlobalRef retained by JNI_OnLoad.
        // NewLocalRef returns a reference owned by the local frame below, which
        // is exactly the reference kind JObject::from_raw requires.
        let local = unsafe {
            let table = (*interface)
                .as_ref()
                .ok_or(::jni::errors::Error::NullDeref("JNIEnv function table"))?;
            let new_local_ref = table
                .NewLocalRef
                .ok_or(::jni::errors::Error::JNIEnvMethodNotFound("NewLocalRef"))?;
            new_local_ref(interface, global)
        };
        if local.is_null() {
            return Err(::jni::errors::Error::NullPtr("NewLocalRef"));
        }
        // SAFETY: NewLocalRef returned a unique live local reference in the
        // current thread's active local frame.
        Ok(unsafe { JObject::from_raw(local) })
    }

    pub(crate) fn with_activity_class<T>(
        f: impl FnOnce(&mut ::jni::JNIEnv, &JClass) -> ::jni::errors::Result<T>,
    ) -> Result<T, String> {
        let ctx = ndk_context::android_context();
        // SAFETY: `ndk_context` was initialised in JNI_OnLoad with the
        // process JavaVM and a leaked global ref to the Application; both
        // stay valid for the life of the process.
        let vm = unsafe { ::jni::JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        env.with_local_frame(8, |env| {
            let app = local_ref_from_global(env, ctx.context().cast())?;
            let loader = env
                .call_method(&app, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
                .and_then(|v| v.l())?;
            let name = env.new_string(ACTIVITY)?;
            let class = env
                .call_method(
                    &loader,
                    "loadClass",
                    "(Ljava/lang/String;)Ljava/lang/Class;",
                    &[JValue::Object(&name)],
                )
                .and_then(|v| v.l())?;
            let class = JClass::from(class);
            f(env, &class)
        })
        .map_err(|e| format!("{ACTIVITY}: {e}"))
    }

    pub fn state(mask: i32) -> Result<i32, String> {
        with_activity_class(|env, class| {
            env.call_static_method(class, "avPermissionState", "(I)I", &[JValue::Int(mask)])
                .and_then(|v| v.i())
        })
    }

    pub fn request(mask: i32) -> Result<(), String> {
        with_activity_class(|env, class| {
            env.call_static_method(class, "requestAvPermissions", "(I)V", &[JValue::Int(mask)])
                .map(|_| ())
        })
    }
}

/// Open the privacy controls for the selected device (the app's page on mobile).
pub fn open_settings(camera: bool) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let _ = camera;
        jni::with_activity_class(|env, class| {
            env.call_static_method(class, "openAppSettings", "()V", &[])
                .map(|_| ())
        })
    }
    #[cfg(target_os = "ios")]
    {
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
        let _ = camera;
        crate::tutoring::media::main_thread::run_on_main_thread(|| {
            // SAFETY: UIKit requires its shared application on the main thread.
            // All selectors below use Foundation/UIKit object or void returns.
            unsafe {
                let app: Retained<AnyObject> = msg_send![class!(UIApplication), sharedApplication];
                let text: Retained<AnyObject> =
                    msg_send![class!(NSString), stringWithUTF8String: c"app-settings:".as_ptr()];
                let url: Retained<AnyObject> = msg_send![class!(NSURL), URLWithString: &*text];
                let options: Retained<AnyObject> = msg_send![class!(NSDictionary), dictionary];
                let _: () = msg_send![&*app, openURL: &*url, options: &*options, completionHandler: None::<&block2::Block<dyn Fn(objc2::runtime::Bool)>>];
            }
            Ok(())
        })
    }
    #[cfg(desktop)]
    {
        use std::process::Command;
        #[cfg(target_os = "macos")]
        let result = Command::new("open")
            .arg(if camera {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera"
            } else {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
            })
            .status();
        #[cfg(target_os = "windows")]
        let result = Command::new("explorer.exe")
            .arg(if camera {
                "ms-settings:privacy-webcam"
            } else {
                "ms-settings:privacy-microphone"
            })
            .spawn()
            .map(|_| ());
        #[cfg(all(desktop, not(any(target_os = "macos", target_os = "windows"))))]
        let result = Command::new("gnome-control-center")
            .arg(if camera { "camera" } else { "microphone" })
            .spawn()
            .or_else(|_| Command::new("systemsettings").spawn());
        result.map(|_| ()).map_err(|e| e.to_string())
    }
}
