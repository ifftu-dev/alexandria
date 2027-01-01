//! Media-capture permission on macOS and iOS: which frame may use the camera
//! and microphone.
//!
//! `WKWebView` asks its UIDelegate about every `getUserMedia` call
//! (`webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:`),
//! and plugin iframes share the main window's webview, so the one delegate
//! answers for the app's page and for every frame:
//!
//! - the app's own page gets the platform's consent (WebKit's prompt on
//!   macOS, the system's on iOS);
//! - a plugin frame gets what the user granted that plugin, by the address of
//!   the frame that asks. Grants are recorded by the host when the user
//!   consents in PluginHost.vue (see [`grant`] / [`revoke_all`]);
//! - any other frame, package content included, gets nothing.
//!
//! The in-app prompt alone would not be a boundary: a plugin can call
//! `getUserMedia()` without asking the host. The iframe's `allow` attribute is
//! built from the same grants, so the two layers agree.

use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, NSObject, Sel};
use objc2::{msg_send, sel, ClassType};
use objc2_foundation::NSString;

/// WKPermissionDecision values:
///   0 = prompt, 1 = grant, 2 = deny.
const WK_PERMISSION_DECISION_GRANT: i64 = 1;
const WK_PERMISSION_DECISION_PROMPT: i64 = 0;
/// WKPermissionDecision: deny.
const WK_PERMISSION_DECISION_DENY: i64 = 2;

/// `_WKCaptureType` values as WebKit passes them.
const WK_CAPTURE_TYPE_CAMERA: i64 = 0;
const WK_CAPTURE_TYPE_MICROPHONE: i64 = 1;
const WK_CAPTURE_TYPE_CAMERA_AND_MICROPHONE: i64 = 2;

/// What the user has consented to for the plugin currently mounted.
///
/// One cell rather than a map because one plugin iframe is mounted at a time
/// and the host clears this on teardown (see `PluginHost.vue`).
#[derive(Clone)]
pub struct MediaGrant {
    pub plugin_cid: String,
    pub camera: bool,
    pub microphone: bool,
}

static GRANT: std::sync::Mutex<Option<MediaGrant>> = std::sync::Mutex::new(None);

/// Record what the user granted the plugin being mounted.
pub fn grant(granted: MediaGrant) {
    if let Ok(mut g) = GRANT.lock() {
        *g = Some(granted);
    }
}

/// Drop every grant. Called when a plugin is torn down, so a grant cannot
/// outlive the plugin it was given to.
pub fn revoke_all() {
    if let Ok(mut g) = GRANT.lock() {
        *g = None;
    }
}

/// Whether the user has consented to this capture type.
///
/// `CameraAndMicrophone` needs both — a partial grant is a denial, because
/// WebKit gives us one answer for the pair and answering "yes" would hand over
/// the half that was never consented to.
fn capture_is_granted(capture_type: i64, g: &MediaGrant) -> bool {
    match capture_type {
        WK_CAPTURE_TYPE_CAMERA => g.camera,
        WK_CAPTURE_TYPE_MICROPHONE => g.microphone,
        WK_CAPTURE_TYPE_CAMERA_AND_MICROPHONE => g.camera && g.microphone,
        // An unrecognised capture type is one this build does not know how to
        // ask consent for, so it cannot have been consented to.
        _ => false,
    }
}

/// The frame that asks, by its own origin rather than the page's.
struct Frame<'a> {
    main: bool,
    protocol: &'a str,
    host: &'a str,
}

impl Frame<'_> {
    fn is_app_page(&self) -> bool {
        // A development page on a phone is served from the computer's address.
        let dev_server = cfg!(debug_assertions)
            && self.protocol == "http"
            && (cfg!(target_os = "ios") || matches!(self.host, "localhost" | "127.0.0.1"));
        self.main && ((self.protocol == "tauri" && self.host == "localhost") || dev_server)
    }

    fn is_plugin(&self, cid: &str) -> bool {
        !self.main && self.protocol == "plugin" && self.host == cid
    }
}

fn capture_decision(frame: &Frame, capture_type: i64, granted: Option<&MediaGrant>) -> i64 {
    if !matches!(
        capture_type,
        WK_CAPTURE_TYPE_CAMERA | WK_CAPTURE_TYPE_MICROPHONE | WK_CAPTURE_TYPE_CAMERA_AND_MICROPHONE
    ) {
        return WK_PERMISSION_DECISION_DENY;
    }
    if frame.is_app_page() {
        // Sentinel/course camera controls live in the trusted main frame,
        // outside PluginHost's grants. macOS has WebKit ask for consent there;
        // on iOS the system has its own prompt.
        return if cfg!(target_os = "ios") {
            WK_PERMISSION_DECISION_GRANT
        } else {
            WK_PERMISSION_DECISION_PROMPT
        };
    }
    match granted {
        Some(granted)
            if frame.is_plugin(&granted.plugin_cid)
                && capture_is_granted(capture_type, granted) =>
        {
            WK_PERMISSION_DECISION_GRANT
        }
        _ => WK_PERMISSION_DECISION_DENY,
    }
}

/// Install our UIDelegate on the given WKWebView. Idempotent across calls
/// (the dynamic class is created once and cached). The delegate object
/// itself is leaked so the WKWebView's weak reference stays valid for
/// the app lifetime.
///
/// SAFETY: `wk_webview` must be a valid retained `WKWebView` pointer.
pub fn install(wk_webview: &AnyObject) {
    let cls = delegate_class();
    unsafe {
        let original: *mut AnyObject = msg_send![wk_webview, UIDelegate];
        if !original.is_null() && (*original).class() == cls {
            return;
        }
        let Some(delegate) = make_delegate(original) else {
            log::warn!("webview: media-grant delegate alloc returned nil");
            return;
        };
        let _: () = msg_send![wk_webview, setUIDelegate: &*delegate];
        // WKWebView holds a weak reference. Keep the proxy and its original
        // Wry delegate alive for the app lifetime.
        std::mem::forget(delegate);
    }
}

// The pointer is retained by the proxy and released in dealloc. Forwarding
// preserves Wry's file pickers, JavaScript dialogs, and other UI callbacks.
unsafe fn original_delegate(this: &AnyObject) -> *mut AnyObject {
    let ivar = delegate_class()
        .instance_variable(c"originalDelegate")
        .expect("delegate ivar");
    unsafe { *ivar.load::<*mut AnyObject>(this) }
}

unsafe fn make_delegate(original: *mut AnyObject) -> Option<Retained<AnyObject>> {
    let cls = delegate_class();
    let delegate: Option<Retained<AnyObject>> = unsafe { msg_send![cls, new] };
    if let Some(delegate) = &delegate {
        let original = unsafe { Retained::retain(original) };
        let ivar = cls
            .instance_variable(c"originalDelegate")
            .expect("delegate ivar");
        unsafe {
            *ivar.load_ptr::<*mut AnyObject>(delegate) = original
                .map(Retained::into_raw)
                .unwrap_or(std::ptr::null_mut());
        }
    }
    delegate
}

fn delegate_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"AlexMediaGrantDelegate", NSObject::class())
            .expect("AlexMediaGrantDelegate class name collision");
        builder.add_ivar::<*mut AnyObject>(c"originalDelegate");

        unsafe extern "C-unwind" fn responds(this: &AnyObject, _cmd: Sel, selector: Sel) -> Bool {
            if this.class().responds_to(selector) {
                return Bool::YES;
            }
            let original = unsafe { original_delegate(this) };
            if original.is_null() {
                Bool::NO
            } else {
                unsafe { msg_send![original, respondsToSelector: selector] }
            }
        }
        unsafe extern "C-unwind" fn forward(this: &AnyObject, _cmd: Sel, _selector: Sel) -> *mut AnyObject {
            unsafe { original_delegate(this) }
        }
        unsafe extern "C-unwind" fn dealloc(this: &AnyObject, _cmd: Sel) {
            unsafe {
                drop(Retained::<AnyObject>::from_raw(original_delegate(this)));
                let _: () = msg_send![super(this, NSObject::class()), dealloc];
            }
        }
        unsafe {
            builder.add_method(sel!(respondsToSelector:), responds as unsafe extern "C-unwind" fn(_, _, _) -> _);
            builder.add_method(sel!(forwardingTargetForSelector:), forward as unsafe extern "C-unwind" fn(_, _, _) -> _);
            builder.add_method(sel!(dealloc), dealloc as unsafe extern "C-unwind" fn(_, _) -> _);
        }

        // -- requestMediaCapturePermissionForOrigin --
        // `webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:`
        // Signature (id, SEL, id, id, id, NSInteger, void(^)(NSInteger))
        unsafe extern "C-unwind" fn request_media_capture(
            _this: *mut AnyObject,
            _cmd: Sel,
            _webview: *mut AnyObject,
            _origin: *mut AnyObject,
            _frame: *mut AnyObject,
            capture_type: i64,
            decision_handler: *mut block2::Block<dyn Fn(i64)>,
        ) {
            if decision_handler.is_null() {
                return;
            }
            if _frame.is_null() {
                unsafe { (*decision_handler).call((WK_PERMISSION_DECISION_DENY,)) };
                return;
            }
            let frame_info = unsafe { &*_frame };
            let main: bool = unsafe { msg_send![frame_info, isMainFrame] };
            let origin: Option<Retained<AnyObject>> =
                unsafe { msg_send![frame_info, securityOrigin] };
            let (protocol, host) = match origin {
                Some(origin) => {
                    let protocol: Retained<NSString> = unsafe { msg_send![&*origin, protocol] };
                    let host: Retained<NSString> = unsafe { msg_send![&*origin, host] };
                    (protocol.to_string(), host.to_string())
                }
                None => Default::default(),
            };
            let frame = Frame {
                main,
                protocol: &protocol,
                host: &host,
            };
            let granted = GRANT.lock().ok().and_then(|g| g.clone());
            let decision = capture_decision(&frame, capture_type, granted.as_ref());
            if decision == WK_PERMISSION_DECISION_DENY {
                log::warn!(
                    "webview: denying media capture (type {capture_type}) — no matching user grant"
                );
            }
            unsafe { (*decision_handler).call((decision,)) };
        }
        unsafe {
            builder.add_method(
                sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:),
                request_media_capture
                    as unsafe extern "C-unwind" fn(_, _, _, _, _, _, _) -> _,
            );
        }

        // -- requestDeviceOrientationAndMotionPermissionForOrigin --
        // Some macOS WebKit versions also call this for sensor APIs. Granted:
        // orientation and motion on a desktop machine reveal nothing about the
        // person, no Alexandria capability gates them, and a denial breaks
        // plugins that read them for layout. Spelled out rather than left as
        // "symmetry" so the difference from media capture is on the record.
        // macOS only; iOS keeps WebKit's own prompt.
        #[cfg(target_os = "macos")]
        unsafe extern "C-unwind" fn request_device_motion(
            _this: *mut AnyObject,
            _cmd: Sel,
            _webview: *mut AnyObject,
            _origin: *mut AnyObject,
            _frame: *mut AnyObject,
            decision_handler: *mut block2::Block<dyn Fn(i64)>,
        ) {
            if decision_handler.is_null() {
                return;
            }
            unsafe { (*decision_handler).call((WK_PERMISSION_DECISION_GRANT,)) };
        }
        #[cfg(target_os = "macos")]
        unsafe {
            builder.add_method(
                sel!(webView:requestDeviceOrientationAndMotionPermissionForOrigin:initiatedByFrame:decisionHandler:),
                request_device_motion
                    as unsafe extern "C-unwind" fn(_, _, _, _, _, _) -> _,
            );
        }

        builder.register()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_proxy_preserves_optional_file_picker_callback() {
        unsafe extern "C-unwind" fn open_panel(
            _this: &AnyObject,
            _cmd: Sel,
            _webview: *mut AnyObject,
            _parameters: *mut AnyObject,
            _frame: *mut AnyObject,
            completion: *mut block2::Block<dyn Fn(*mut AnyObject)>,
        ) {
            unsafe { (*completion).call((std::ptr::null_mut(),)) };
        }
        unsafe {
            let mut builder =
                ClassBuilder::new(c"AlexOriginalUIDelegateTest", NSObject::class()).unwrap();
            let selector =
                sel!(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:);
            builder.add_method(
                selector,
                open_panel as unsafe extern "C-unwind" fn(_, _, _, _, _, _) -> _,
            );
            let original: Retained<AnyObject> = msg_send![builder.register(), new];
            let proxy = make_delegate(Retained::as_ptr(&original).cast_mut()).unwrap();
            drop(original);

            let responds: bool = msg_send![&*proxy, respondsToSelector: selector];
            assert!(responds);
            let media: bool = msg_send![&*proxy, respondsToSelector: sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:)];
            assert!(media);
            let unknown: bool = msg_send![&*proxy, respondsToSelector: sel!(alexUnknownCallback)];
            assert!(!unknown);

            let called = std::cell::Cell::new(false);
            let completion = block2::RcBlock::new(|_urls: *mut AnyObject| called.set(true));
            let nil = std::ptr::null_mut::<AnyObject>();
            let _: () = msg_send![&*proxy, webView: nil, runOpenPanelWithParameters: nil, initiatedByFrame: nil, completionHandler: &*completion];
            assert!(called.get());
        }
    }

    const CID: &str = "aaaa";

    fn frame(main: bool, protocol: &'static str, host: &'static str) -> Frame<'static> {
        Frame {
            main,
            protocol,
            host,
        }
    }

    fn granted(camera: bool, microphone: bool) -> Option<MediaGrant> {
        Some(MediaGrant {
            plugin_cid: CID.into(),
            camera,
            microphone,
        })
    }

    fn decide(frame: Frame, capture_type: i64, granted: Option<MediaGrant>) -> i64 {
        capture_decision(&frame, capture_type, granted.as_ref())
    }

    #[test]
    fn the_apps_page_gets_the_platforms_consent_and_other_top_level_pages_nothing() {
        let app = || frame(true, "tauri", "localhost");
        assert_eq!(
            decide(app(), WK_CAPTURE_TYPE_CAMERA, None),
            WK_PERMISSION_DECISION_PROMPT
        );
        assert_eq!(
            decide(app(), 99, granted(true, true)),
            WK_PERMISSION_DECISION_DENY
        );
        for page in [
            frame(true, "https", "example.org"),
            frame(true, "package", "localhost"),
            frame(true, "plugin", CID),
        ] {
            assert_eq!(
                decide(page, WK_CAPTURE_TYPE_CAMERA, granted(true, true)),
                WK_PERMISSION_DECISION_DENY
            );
        }
    }

    #[test]
    fn a_grant_answers_for_the_frame_of_the_plugin_it_was_given_to() {
        let plugin = || frame(false, "plugin", CID);
        assert_eq!(
            decide(plugin(), WK_CAPTURE_TYPE_CAMERA, None),
            WK_PERMISSION_DECISION_DENY
        );
        assert_eq!(
            decide(plugin(), WK_CAPTURE_TYPE_CAMERA, granted(true, false)),
            WK_PERMISSION_DECISION_GRANT
        );
        for partial in [
            WK_CAPTURE_TYPE_MICROPHONE,
            WK_CAPTURE_TYPE_CAMERA_AND_MICROPHONE,
            99,
        ] {
            assert_eq!(
                decide(plugin(), partial, granted(true, false)),
                WK_PERMISSION_DECISION_DENY
            );
        }
        for other in [
            frame(false, "plugin", "bbbb"),
            frame(false, "package", "localhost"),
            frame(false, "tauri", "localhost"),
            frame(false, "http", CID),
            frame(false, "", ""),
        ] {
            assert_eq!(
                decide(other, WK_CAPTURE_TYPE_CAMERA, granted(true, true)),
                WK_PERMISSION_DECISION_DENY
            );
        }
    }
}
