//! WebKit's own limits on what a webview sends, on macOS, iOS and Linux: they
//! hold for every frame, document and element, whatever script runs there.
//!
//! - Content rules block every `http` and `ws` request but the cmi5 session
//!   endpoint's address and, in development, the dev server's. The app's page
//!   needs no others: it reaches the network through the backend.
//! - On macOS and Linux peer connections are turned off. iOS has no public
//!   switch for them; there `untrusted_page::frame_limits` removes them in
//!   every frame.
//!
//! WebKit compiles the rules in the background. On macOS and iOS the plugin
//! and package schemes answer only once they are in place on the main window
//! ([`when_installed`]); a unit's own window opens blank and gets its page
//! after its own are (`unit_window`).

use url::Url;

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
#[cfg(target_os = "linux")]
mod gtk;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod readiness;

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple::limit;
#[cfg(target_os = "linux")]
pub use gtk::limit;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use readiness::{installed, when_installed};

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
        rule(
            r"^http://127\.0\.0\.1:[0-9]+/".into(),
            "ignore-previous-rules",
        ),
    ];
    if let Some((server, host)) = dev_server.and_then(|url| Some((url, url.host_str()?))) {
        let host = host.replace('.', r"\.");
        let port = server
            .port()
            .map_or(String::new(), |port| format!(":{port}"));
        for scheme in ["http", "ws"] {
            rules.push(rule(
                format!("^{scheme}://{host}{port}/"),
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

/// Where WebKitGTK keeps the compiled rules.
#[cfg(target_os = "linux")]
pub fn filter_store<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> tauri::Result<std::path::PathBuf> {
    use tauri::Manager;
    Ok(app.path().app_cache_dir()?.join("webview-rules"))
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
            (r"^http://127\.0\.0\.1:[0-9]+/", allow),
        ]
        .map(|(filter, action)| (filter.to_string(), action.to_string()));
        assert_eq!(listed(None), release);
        let development = listed(Some("http://192.168.1.5:5173/"));
        assert_eq!(development[..3], release);
        assert_eq!(
            development[3..],
            [
                (
                    r"^http://192\.168\.1\.5:5173/".to_string(),
                    allow.to_string()
                ),
                (r"^ws://192\.168\.1\.5:5173/".to_string(), allow.to_string()),
            ]
        );
    }
}
