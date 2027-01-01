//! Backend commands answer the app's own page in the main window and nothing
//! else. Plugin frames, package frames and a package unit's own window work
//! through their message channels and native events.
//!
//! Three layers, each enforced on its own:
//!
//! 1. **The bridge script** (`command_bridge.js`, installed with
//!    `Builder::invoke_system`) carries the per-run key Tauri checks on every
//!    call. It sets itself up only in a top-level document at one of the
//!    app's own addresses, so no other document holds the key.
//! 2. **The permission manifest** (`permissions/app-commands.toml`, generated
//!    from `generate_handler!` by `npm run generate:tauri-commands`) is
//!    granted to the `main` window only, in `capabilities/default.json`.
//! 3. **This gate**, in front of the invoke handler, checks the window, the
//!    page that window shows, and the request's `Origin`.
//!
//! What the gate can see depends on how a call arrives. Over the `ipc`
//! scheme (macOS, iOS, Linux, Windows) the webview itself sets `Origin` to
//! the calling document's. Over the message channel (Android always, the
//! others as a fallback) no origin comes with the call, and Android names the
//! main page as the sender whichever frame sent it. There the gate knows only
//! the window and its page; telling a frame from the page is the job of the
//! bridge script and of `patches/wry`, which keep the key out of frames.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::ipc::Invoke;
use tauri::{Config, Runtime};
use url::Url;

/// The only window whose page may call commands.
const MAIN_WINDOW: &str = "main";

const BRIDGE_JS: &str = include_str!("command_bridge.js");

/// The addresses the app's own page is served from, as `scheme://host[:port]`.
/// A development build adds its dev server; a release build has only the
/// address of the embedded page.
fn app_addresses(config: &Config, dev: bool) -> Vec<String> {
    let embedded = if cfg!(any(windows, target_os = "android")) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    let dev_server = config.build.dev_url.as_ref().filter(|_| dev);
    std::iter::once(embedded.to_string())
        .chain(dev_server.and_then(address_of))
        .collect()
}

fn address_of(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{}://{host}:{port}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    })
}

pub struct CommandGate {
    addresses: Vec<String>,
    /// Whether the main window shows the app's page. It opens on it.
    main_shows_app: AtomicBool,
}

impl CommandGate {
    pub fn new(config: &Config) -> Arc<Self> {
        Self::with_addresses(app_addresses(config, tauri::is_dev()))
    }

    fn with_addresses(addresses: Vec<String>) -> Arc<Self> {
        Arc::new(Self {
            addresses,
            main_shows_app: AtomicBool::new(true),
        })
    }

    /// The script for `Builder::invoke_system`; Tauri fills in the key.
    pub fn bridge_script(&self) -> String {
        BRIDGE_JS
            .replace(
                "__APP_ADDRESSES__",
                &serde_json::json!(self.addresses).to_string(),
            )
            .replace(
                "__OS_NAME__",
                &serde_json::json!(std::env::consts::OS).to_string(),
            )
    }

    /// Follows the top-level document of each window.
    pub fn page_started(&self, window: &str, url: &Url) {
        if window == MAIN_WINDOW {
            self.main_shows_app
                .store(self.is_app_address(url), Ordering::SeqCst);
        }
    }

    fn is_app_address(&self, url: &Url) -> bool {
        address_of(url).is_some_and(|address| self.addresses.contains(&address))
    }

    /// Whether a call from `window` may reach a command. `origin` is the
    /// request's `Origin` header when it has one (see the module docs).
    fn allows(&self, window: &str, origin: Option<&[u8]>) -> bool {
        window == MAIN_WINDOW
            && self.main_shows_app.load(Ordering::SeqCst)
            && origin.is_none_or(|origin| {
                std::str::from_utf8(origin)
                    .ok()
                    .and_then(|origin| Url::parse(origin).ok())
                    .is_some_and(|origin| self.is_app_address(&origin))
            })
    }

    /// Puts the gate in front of the command handler.
    pub fn guard<R: Runtime>(
        self: Arc<Self>,
        handler: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
    ) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
        move |invoke| {
            let message = &invoke.message;
            let origin = message.headers().get("Origin").map(|o| o.as_bytes());
            if self.allows(message.webview_ref().label(), origin) {
                return handler(invoke);
            }
            log::warn!(
                "command {} refused: window {}, origin {:?}",
                message.command(),
                message.webview_ref().label(),
                message.headers().get("Origin"),
            );
            invoke
                .resolver
                .reject("commands are available to the app's own page only");
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::test::{get_ipc_response, mock_builder, MockRuntime, INVOKE_KEY};
    use tauri::webview::InvokeRequest;

    /// Stands in for the registered command of the same name, so the app's
    /// real permission manifest and capabilities decide who reaches it.
    #[tauri::command]
    fn check_health() -> &'static str {
        "reached"
    }

    /// A command the permission manifest does not list.
    #[tauri::command]
    fn unlisted_probe() -> &'static str {
        "reached"
    }

    const EMBEDDED: &str = if cfg!(any(windows, target_os = "android")) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };

    fn config(dev_url: &str) -> Config {
        serde_json::from_value(serde_json::json!({
            "identifier": "org.alexandria.test",
            "build": { "devUrl": dev_url },
        }))
        .unwrap()
    }

    fn call(
        webview: &tauri::WebviewWindow<MockRuntime>,
        cmd: &str,
        url: &str,
        origin: Option<&str>,
    ) -> Result<String, String> {
        let mut headers = tauri::http::HeaderMap::new();
        if let Some(origin) = origin {
            headers.insert("Origin", origin.parse().unwrap());
        }
        get_ipc_response(
            webview,
            InvokeRequest {
                cmd: cmd.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: url.parse().unwrap(),
                body: tauri::ipc::InvokeBody::default(),
                headers,
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize().unwrap())
        .map_err(|error| error.to_string())
    }

    fn window(app: &tauri::App<MockRuntime>, label: &str) -> tauri::WebviewWindow<MockRuntime> {
        use tauri::Manager;
        app.get_webview_window(label).unwrap_or_else(|| {
            tauri::WebviewWindowBuilder::new(app, label, Default::default())
                .build()
                .unwrap()
        })
    }

    #[test]
    fn the_app_is_known_by_its_embedded_address_and_in_development_its_dev_server() {
        let config = config("http://localhost:5173/");
        assert_eq!(app_addresses(&config, false), [EMBEDDED]);
        assert_eq!(
            app_addresses(&config, true),
            [EMBEDDED, "http://localhost:5173"]
        );
    }

    /// The gate alone: Tauri's test context has no permission manifest.
    #[test]
    fn the_gate_answers_the_app_page_and_refuses_every_other_caller() {
        let gate =
            CommandGate::with_addresses(app_addresses(&config("http://localhost:5173"), true));
        let app = mock_builder()
            .invoke_handler(gate.clone().guard(tauri::generate_handler![check_health]))
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let main = window(&app, "main");
        let unit = window(&app, "cmi5-unit-1");
        let ask = |webview, origin| call(webview, "check_health", EMBEDDED, origin);

        for origin in [Some(EMBEDDED), Some("http://localhost:5173"), None] {
            assert_eq!(ask(&main, origin).as_deref(), Ok("reached"), "{origin:?}");
        }
        for origin in [
            "plugin://bafyplugin",
            "http://plugin.localhost",
            "package://localhost",
            "http://package.localhost",
            "http://localhost:5174",
            "null",
        ] {
            assert!(ask(&main, Some(origin)).is_err(), "{origin}");
        }
        for origin in [Some(EMBEDDED), Some("package://localhost"), None] {
            assert!(ask(&unit, origin).is_err(), "{origin:?}");
        }

        // A main window showing anything but the app has no commands, and
        // another window's page changes nothing for it.
        gate.page_started("main", &"package://localhost/launch/".parse().unwrap());
        assert!(ask(&main, None).is_err());
        gate.page_started("cmi5-unit-1", &format!("{EMBEDDED}/").parse().unwrap());
        assert!(ask(&main, None).is_err());
        gate.page_started("main", &format!("{EMBEDDED}/home").parse().unwrap());
        assert!(ask(&main, None).is_ok());
    }

    /// The app's real manifest and capabilities, with no gate in front.
    #[test]
    fn the_manifest_grants_registered_commands_to_the_main_window_only() {
        let app = mock_builder()
            .invoke_handler(tauri::generate_handler![check_health, unlisted_probe])
            .build(crate::app_context())
            .unwrap();
        let main = window(&app, "main");
        let unit = window(&app, "cmi5-unit-1");
        assert_eq!(
            call(&main, "check_health", EMBEDDED, None).as_deref(),
            Ok("reached")
        );
        assert!(call(&main, "unlisted_probe", EMBEDDED, None).is_err());
        assert!(call(&main, "check_health", "https://example.org", None).is_err());
        for url in [EMBEDDED, "package://localhost/launch/index.html"] {
            assert!(call(&unit, "check_health", url, None).is_err(), "{url}");
            assert!(
                call(&unit, "plugin:event|listen", url, None).is_err(),
                "{url}"
            );
        }
    }

    /// Tauri's own plugin commands ask for the key like every other command.
    #[test]
    fn a_plugin_command_is_answered_only_with_the_key() {
        let app = mock_builder().build(crate::app_context()).unwrap();
        let main = window(&app, "main");
        let answered = |key: &str| {
            let (tx, rx) = std::sync::mpsc::channel();
            let webview: &tauri::Webview<MockRuntime> = main.as_ref();
            webview.clone().on_message(
                InvokeRequest {
                    cmd: "plugin:app|version".into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: EMBEDDED.parse().unwrap(),
                    body: tauri::ipc::InvokeBody::default(),
                    headers: Default::default(),
                    invoke_key: key.into(),
                },
                Box::new(move |_, _, response, _, _| {
                    let _ = tx.send(matches!(response, tauri::ipc::InvokeResponse::Ok(_)));
                }),
            );
            rx.recv_timeout(std::time::Duration::from_secs(5)).ok()
        };
        assert_eq!(answered(INVOKE_KEY), Some(true));
        assert_eq!(answered("another key"), None);
    }

    #[test]
    fn the_bridge_script_is_complete_and_matches_the_tauri_it_was_written_for() {
        let gate = CommandGate::with_addresses(vec![EMBEDDED.into()]);
        let script = gate.bridge_script();
        assert!(script.contains(&format!("[\"{EMBEDDED}\"]")));
        assert!(!script.contains("__APP_ADDRESSES__") && !script.contains("__OS_NAME__"));
        assert_eq!(script.matches("__INVOKE_KEY__").count(), 1);
        // On a Tauri bump, compare `command_bridge.js` with the new release's
        // `scripts/ipc-protocol.js` and `scripts/process-ipc-message-fn.js`.
        assert_eq!(tauri::VERSION, "2.11.5");
    }
}
