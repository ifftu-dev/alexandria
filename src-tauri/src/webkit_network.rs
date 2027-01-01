//! WebKit's own limits on what a webview sends, on macOS and iOS: they hold
//! for every frame, document and element, whatever script runs there.
//!
//! - A content rule list blocks every `http` and `ws` request but the cmi5
//!   session endpoint's address and, in development, the dev server's. The
//!   app's page needs no others: it reaches the network through the backend.
//! - On macOS peer connections are turned off. iOS has no public switch for
//!   them; there `untrusted_page::frame_limits` removes them in every frame.

use std::cell::RefCell;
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

/// The content rules, in WebKit's JSON. Its expressions have no alternation,
/// so each scheme has its own rule.
fn rules(dev_server: Option<&Url>) -> String {
    let rule = |filter: String, action: &str| {
        serde_json::json!({
            "trigger": { "url-filter": filter },
            "action": { "type": action },
        })
    };
    let mut rules = vec![
        rule("^https?:".into(), "block"),
        rule("^wss?:".into(), "block"),
        rule(r"^http://127\.0\.0\.1[:/]".into(), "ignore-previous-rules"),
    ];
    if let Some(host) = dev_server.and_then(Url::host_str) {
        let host = host.replace('.', r"\.");
        for scheme in ["http", "ws"] {
            rules.push(rule(
                format!("^{scheme}://{host}[:/]"),
                "ignore-previous-rules",
            ));
        }
    }
    serde_json::Value::from(rules).to_string()
}

/// The address the app's page is served from in a development build.
pub fn dev_server<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<Url> {
    app.config()
        .build
        .dev_url
        .clone()
        .filter(|_| tauri::is_dev())
}

/// Puts the limits on a webview. Call it on the main thread, before the
/// webview shows untrusted content.
///
/// # Safety
/// `webview` must be a live `WKWebView`.
pub unsafe fn limit(webview: &AnyObject, dev_server: Option<&Url>) {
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
            return;
        }
        let store: Option<Retained<AnyObject>> =
            msg_send![class!(WKContentRuleListStore), defaultStore];
        let Some(store) = store else {
            log::error!("webview: no content rule list store; requests are limited by policy only");
            return;
        };
        let compiled = RcBlock::new(move |rules: *mut AnyObject, error: *mut AnyObject| {
            let Some(rules) = Retained::retain(rules) else {
                let reason: Option<Retained<NSString>> = match NonNull::new(error) {
                    Some(error) => msg_send![error.as_ref(), localizedDescription],
                    None => None,
                };
                log::error!("webview: content rules not compiled: {reason:?}");
                return;
            };
            let _: () = msg_send![&*content, addContentRuleList: &*rules];
            RULES.set(Some(rules));
        });
        let _: () = msg_send![
            &*store,
            compileContentRuleListForIdentifier: &*NSString::from_str("untrusted-content"),
            encodedContentRuleList: &*NSString::from_str(&rules(dev_server)),
            completionHandler: &*compiled
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_host_is_blocked_but_the_session_endpoint_and_the_dev_server() {
        let listed = |dev_server: Option<&str>| -> Vec<(String, String)> {
            let dev_server = dev_server.map(|url| Url::parse(url).unwrap());
            let rules: Vec<serde_json::Value> =
                serde_json::from_str(&rules(dev_server.as_ref())).unwrap();
            let text = |value: &serde_json::Value| value.as_str().unwrap().to_string();
            rules
                .iter()
                .map(|rule| {
                    (
                        text(&rule["trigger"]["url-filter"]),
                        text(&rule["action"]["type"]),
                    )
                })
                .collect()
        };
        let allow = "ignore-previous-rules";
        let release = [
            ("^https?:", "block"),
            ("^wss?:", "block"),
            (r"^http://127\.0\.0\.1[:/]", allow),
        ]
        .map(|(filter, action)| (filter.to_string(), action.to_string()));
        assert_eq!(listed(None), release);
        let development = listed(Some("http://192.168.1.5:5173/"));
        assert_eq!(development[..3], release);
        assert_eq!(
            development[3..],
            [
                (r"^http://192\.168\.1\.5[:/]".to_string(), allow.to_string()),
                (r"^ws://192\.168\.1\.5[:/]".to_string(), allow.to_string()),
            ]
        );
    }
}
