//! Launch handoff: every native launch surface uses the web first-paint
//! background (`index.html`), so no colour flashes before the opening.
//!
//! On desktop the main window is created hidden (`tauri.conf.json`) and the
//! frontend shows it on its first frame (`src/composables/launchWindow.ts`).
//! [`install`] gives the hidden window the theme background and shows it after
//! [`SHOW_FALLBACK`] if the webview never got that far.
//!
//! On iOS the launch screen fades into the webview before WebKit has painted
//! the page, and an opaque `WKWebView` is white until then. There [`install`]
//! gives the webview the launch screen's own adaptive colour.
//!
//! The iOS launch screen and the Android splash/window background carry the
//! same colours as native resources; the test below keeps all of them in step.

use tauri::window::Color;
use tauri::Theme;

/// Web first-paint background in light mode (`index.html`).
pub const LIGHT_BACKGROUND: Color = Color(0xf7, 0xf6, 0xf3, 0xff);
/// Web first-paint background in dark mode (`index.html`).
pub const DARK_BACKGROUND: Color = Color(0x00, 0x00, 0x00, 0xff);

/// Shows the window even if the webview never runs its first-paint handoff.
#[cfg(desktop)]
pub const SHOW_FALLBACK: std::time::Duration = std::time::Duration::from_secs(2);

/// The launch background for a window theme.
pub fn background_for(theme: Theme) -> Color {
    match theme {
        Theme::Dark => DARK_BACKGROUND,
        _ => LIGHT_BACKGROUND,
    }
}

/// Gives the hidden main window the theme background and arms the fallback
/// that shows it if the frontend does not.
#[cfg(desktop)]
pub fn install<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Manager;

    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    // The window theme is the OS appearance until the frontend applies the
    // user's choice; the web first paint makes the same call for `system`.
    let theme = window.theme().unwrap_or(Theme::Light);
    if let Err(e) = window.set_background_color(Some(background_for(theme))) {
        log::warn!("launch window background: {e}");
    }
    std::thread::spawn(move || {
        std::thread::sleep(SHOW_FALLBACK);
        if !window.is_visible().unwrap_or(false) {
            log::warn!("frontend did not show the window; showing it now");
            let _ = window.show();
        }
    });
}

/// The asset catalogue colour behind the iOS launch screen
/// (`LaunchScreen.storyboard`), light and dark.
#[cfg(any(target_os = "ios", test))]
const IOS_LAUNCH_COLOR: &std::ffi::CStr = c"LaunchBackground";

/// Paints the main webview like the launch screen until the page paints.
///
/// Tauri builds the window just before its setup hook, on the main thread, so
/// called from there this lands before the webview's first frame.
#[cfg(target_os = "ios")]
pub fn install<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use tauri::Manager;

    let Some(webview) = app.get_webview_window("main") else {
        return;
    };
    let painted = webview.with_webview(|platform| {
        // SAFETY: WRY owns a live WKWebView for the duration of this callback,
        // which runs on the main thread. `stringWithUTF8String:` gets a
        // NUL-terminated string, and `colorNamed:` may return nil.
        unsafe {
            let name: Retained<AnyObject> = objc2::msg_send![
                objc2::class!(NSString),
                stringWithUTF8String: IOS_LAUNCH_COLOR.as_ptr()
            ];
            let color: Option<Retained<AnyObject>> =
                objc2::msg_send![objc2::class!(UIColor), colorNamed: &*name];
            match color {
                Some(color) => paint(&*(platform.inner() as *const AnyObject), &color),
                None => log::warn!("launch background colour is missing from the app bundle"),
            }
        }
    });
    if let Err(e) = painted {
        log::warn!("launch webview background: {e}");
    }
}

/// Shows `color` wherever the page has not painted. An opaque webview would
/// fill that with white instead.
///
/// # Safety
/// `webview` must be a live `UIView` and `color` a live `UIColor`, on the main
/// thread.
#[cfg(any(target_os = "ios", all(test, target_os = "macos")))]
unsafe fn paint(webview: &objc2::runtime::AnyObject, color: &objc2::runtime::AnyObject) {
    let _: () = objc2::msg_send![webview, setOpaque: false];
    let _: () = objc2::msg_send![webview, setBackgroundColor: color];
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn hex(color: Color) -> String {
        format!("#{:02x}{:02x}{:02x}", color.0, color.1, color.2)
    }

    fn read(relative: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .to_lowercase()
    }

    /// iOS colour components, as Xcode writes them.
    fn ios_components(color: Color) -> [String; 3] {
        [("red", color.0), ("green", color.1), ("blue", color.2)]
            .map(|(name, c)| format!("\"{name}\" : \"0x{c:02x}\""))
    }

    #[test]
    fn theme_picks_the_matching_background() {
        assert_eq!(background_for(Theme::Light), LIGHT_BACKGROUND);
        assert_eq!(background_for(Theme::Dark), DARK_BACKGROUND);
    }

    #[test]
    fn native_launch_surfaces_match_the_web_first_paint() {
        let first_paint = read("../index.html");
        assert!(first_paint.contains("'#f7f6f3'"), "index.html light paint");
        assert!(first_paint.contains("'#000000'"), "index.html dark paint");
        assert_eq!(hex(LIGHT_BACKGROUND), "#f7f6f3");
        assert_eq!(hex(DARK_BACKGROUND), "#000000");

        let res = "gen/android/app/src/main/res";
        let light = read(&format!("{res}/values/colors.xml"));
        let dark = read(&format!("{res}/values-night/colors.xml"));
        let entry = |c: Color| {
            format!(
                "<color name=\"launch_background\">#ff{}</color>",
                &hex(c)[1..]
            )
        };
        assert!(light.contains(&entry(LIGHT_BACKGROUND)), "Android light");
        assert!(dark.contains(&entry(DARK_BACKGROUND)), "Android night");
        // The night qualifier outranks the API level, so all four theme
        // variants must carry the launch items.
        for dir in ["values", "values-night", "values-v31", "values-night-v31"] {
            let theme = read(&format!("{res}/{dir}/themes.xml"));
            assert!(
                theme.contains(
                    "<item name=\"android:windowbackground\">@color/launch_background</item>"
                ),
                "{dir} window background"
            );
            if dir.ends_with("v31") {
                assert!(
                    theme.contains("<item name=\"android:windowsplashscreenbackground\">@color/launch_background</item>")
                        && theme.contains("<item name=\"android:windowsplashscreenanimatedicon\">@drawable/launch_mark</item>"),
                    "{dir} splash"
                );
            }
        }

        let colorset = read("gen/apple/Assets.xcassets/LaunchBackground.colorset/Contents.json");
        let dark_at = colorset.find("\"dark\"").expect("iOS dark appearance");
        let (any, night) = colorset.split_at(dark_at);
        for c in ios_components(LIGHT_BACKGROUND) {
            assert!(any.contains(&c), "iOS light component {c}");
        }
        for c in ios_components(DARK_BACKGROUND) {
            assert!(night.contains(&c), "iOS dark component {c}");
        }
        let storyboard = read("gen/apple/LaunchScreen.storyboard");
        let name = IOS_LAUNCH_COLOR.to_str().unwrap().to_lowercase();
        assert_eq!(name, "launchbackground");
        assert!(storyboard.contains(&format!("key=\"backgroundcolor\" name=\"{name}\"")));
        assert!(!storyboard.contains("systembackgroundcolor"));
    }

    #[test]
    fn setup_paints_the_ios_webview_before_other_work() {
        let setup = read("src/lib.rs");
        let call = setup
            .find("#[cfg(any(desktop, target_os = \"ios\"))]\n            launch_window::install(app.handle());")
            .expect("setup installs the launch handoff on desktop and iOS");
        let state = setup.find("app.manage(app_state)").expect("app state");
        assert!(call < state);
    }

    /// Stands in for the `WKWebView`: records what [`paint`] asks of it.
    #[cfg(target_os = "macos")]
    #[test]
    fn paint_makes_the_webview_show_the_launch_colour() {
        use objc2::rc::Retained;
        use objc2::runtime::{AnyObject, NSObject};
        use objc2::{define_class, msg_send, AnyThread, DefinedClass};
        use std::cell::Cell;

        struct Seen {
            opaque: Cell<bool>,
            color: Cell<*const AnyObject>,
        }
        define_class!(
            // SAFETY: NSObject has no subclassing requirements, and the class
            // does not implement Drop.
            #[unsafe(super(NSObject))]
            #[name = "AlexandriaLaunchPaintProbe"]
            #[ivars = Seen]
            struct Probe;

            impl Probe {
                #[unsafe(method(setOpaque:))]
                fn set_opaque(&self, opaque: bool) {
                    self.ivars().opaque.set(opaque);
                }
                #[unsafe(method(setBackgroundColor:))]
                fn set_background_color(&self, color: &AnyObject) {
                    self.ivars().color.set(color);
                }
            }
        );

        let probe = Probe::alloc().set_ivars(Seen {
            opaque: Cell::new(true),
            color: Cell::new(std::ptr::null()),
        });
        // SAFETY: plain NSObject initialisers; the probe answers both setters.
        let (probe, color): (Retained<Probe>, Retained<NSObject>) =
            unsafe { (msg_send![super(probe), init], NSObject::new()) };
        let color: &AnyObject = &color;
        unsafe { paint(&probe, color) };
        assert!(!probe.ivars().opaque.get());
        assert!(std::ptr::eq(probe.ivars().color.get(), color));
    }
}
