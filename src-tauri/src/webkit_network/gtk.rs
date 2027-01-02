//! The limits on a WebKitGTK webview. The crate's own wrapper leaves the
//! content filter calls out, so they are made through its `ffi`.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use url::Url;
use webkit2gtk::glib::translate::ToGlibPtr;
use webkit2gtk::{ffi, gio, glib, SettingsExt, UserContentManager, WebView, WebViewExt};

/// What the compiled filter goes to, and who is told.
struct Waiting {
    content: UserContentManager,
    done: Box<dyn FnOnce(bool)>,
}

/// Puts the limits on a webview and calls `done` with whether the content
/// filter is in place. Call it on the main thread, before the webview shows
/// untrusted content. `store` is a directory for the compiled filter.
pub fn limit(
    webview: &WebView,
    dev_server: Option<&Url>,
    store: &Path,
    done: impl FnOnce(bool) + 'static,
) {
    if let Some(settings) = WebViewExt::settings(webview) {
        settings.set_enable_webrtc(false);
    }
    let path = CString::new(store.as_os_str().as_bytes());
    let (Some(content), Ok(path)) = (webview.user_content_manager(), path) else {
        log::error!("webview: no content filter: nowhere to put it");
        return done(false);
    };
    let rules = glib::Bytes::from_owned(super::rules(dev_server).into_bytes());
    let waiting = Box::into_raw(Box::new(Waiting {
        content,
        done: Box::new(done),
    }));
    // SAFETY: WebKit copies the path and identifier, keeps its own reference
    // to the rules and the store, and calls `saved` once, with `waiting`.
    unsafe {
        let store = ffi::webkit_user_content_filter_store_new(path.as_ptr());
        ffi::webkit_user_content_filter_store_save(
            store,
            c"untrusted-content".as_ptr(),
            rules.to_glib_none().0,
            std::ptr::null_mut(),
            Some(saved),
            waiting.cast(),
        );
        glib::gobject_ffi::g_object_unref(store.cast());
    }
}

unsafe extern "C" fn saved(
    store: *mut glib::gobject_ffi::GObject,
    result: *mut gio::ffi::GAsyncResult,
    waiting: glib::ffi::gpointer,
) {
    // SAFETY: `waiting` is the box `limit` made, given back once; the other
    // pointers are WebKit's for the length of this call, and the filter is
    // owned here.
    unsafe {
        let Waiting { content, done } = *Box::from_raw(waiting.cast::<Waiting>());
        let mut error = std::ptr::null_mut();
        let filter =
            ffi::webkit_user_content_filter_store_save_finish(store.cast(), result, &mut error);
        if filter.is_null() {
            let error: Option<glib::Error> = glib::translate::from_glib_full(error);
            log::error!("webview: content filter not compiled: {error:?}");
            return done(false);
        }
        ffi::webkit_user_content_manager_add_filter(content.to_glib_none().0, filter);
        ffi::webkit_user_content_filter_unref(filter);
        done(true);
    }
}
