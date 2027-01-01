//! The limits on a `WKWebView`.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use url::Url;

thread_local! {
    /// The compiled rule list. WebKit objects stay on the main thread.
    static RULES: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// Puts the limits on a webview and calls `done` with whether the content
/// rules are in place. Call it on the main thread, before the webview shows
/// untrusted content.
///
/// # Safety
/// `webview` must be a live `WKWebView`.
pub unsafe fn limit(
    webview: &AnyObject,
    dev_server: Option<&Url>,
    done: impl FnOnce(bool) + 'static,
) {
    unsafe {
        let config: Retained<AnyObject> = msg_send![webview, configuration];

        #[cfg(target_os = "macos")]
        {
            let preferences: Retained<AnyObject> = msg_send![&*config, preferences];
            let off: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithBool: false];
            let _: () = msg_send![
                &*preferences,
                setValue: &*off,
                forKey: &*NSString::from_str("peerConnectionEnabled")
            ];
        }

        let content: Retained<AnyObject> = msg_send![&*config, userContentController];
        if let Some(rules) = RULES.with_borrow(Clone::clone) {
            let _: () = msg_send![&*content, addContentRuleList: &*rules];
            return done(true);
        }
        let store: Option<Retained<AnyObject>> =
            msg_send![class!(WKContentRuleListStore), defaultStore];
        let Some(store) = store else {
            log::error!("webview: no content rule list store");
            return done(false);
        };
        let done = Cell::new(Some(done));
        let compiled = RcBlock::new(move |rules: *mut AnyObject, error: *mut AnyObject| {
            let rules = Retained::retain(rules);
            if let Some(rules) = &rules {
                let _: () = msg_send![&*content, addContentRuleList: &**rules];
            } else {
                let reason: Option<Retained<NSString>> = match NonNull::new(error) {
                    Some(error) => msg_send![error.as_ref(), localizedDescription],
                    None => None,
                };
                log::error!("webview: content rules not compiled: {reason:?}");
            }
            let installed = rules.is_some();
            // Another window's may be there already.
            if installed {
                RULES.set(rules);
            }
            if let Some(done) = done.take() {
                done(installed);
            }
        });
        let _: () = msg_send![
            &*store,
            compileContentRuleListForIdentifier: &*NSString::from_str("untrusted-content"),
            encodedContentRuleList: &*NSString::from_str(&super::rules(dev_server)),
            completionHandler: &*compiled
        ];
    }
}
