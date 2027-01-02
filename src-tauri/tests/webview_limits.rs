//! The webview's own limits in a real WKWebView, without the content policy
//! or the bootstrap: what WebKit itself refuses, and that a unit's window gets
//! its page only after they are in place. It opens windows, so it runs only
//! when asked:
//!
//! `ALEXANDRIA_WEBVIEW_TESTS=1 cargo test -p alexandria-node --test webview_limits`

#[cfg(target_os = "macos")]
#[path = "../src/media_delegate.rs"]
#[allow(dead_code, unused_imports)]
mod media_delegate;
#[cfg(target_os = "macos")]
#[path = "../src/media_grants.rs"]
#[allow(dead_code, unused_imports)]
mod media_grants;
#[cfg(target_os = "macos")]
#[path = "../src/unit_window.rs"]
#[allow(dead_code, unused_imports)]
mod unit_window;
#[cfg(target_os = "macos")]
#[path = "../src/webkit_network/mod.rs"]
#[allow(dead_code, unused_imports)]
mod webkit_network;

#[cfg(target_os = "macos")]
fn main() {
    if std::env::var_os("ALEXANDRIA_WEBVIEW_TESTS").is_none() {
        println!("webview limits: skipped, set ALEXANDRIA_WEBVIEW_TESTS=1 to open windows");
        return;
    }
    run::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod run {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use tauri::http::Response;
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
    use url::Url;

    use crate::{unit_window, webkit_network};

    /// What happened, in order.
    type Log = Arc<Mutex<Vec<String>>>;

    /// A page that says what it found, tries both addresses of the listener,
    /// then goes on to `next`.
    fn page(port: u16, next: &str) -> String {
        format!(
            "<script>
            const name = location.pathname.split('/')[1];
            const say = what => fetch('/said/' + name + ' ' + what);
            (async () => {{
              await say('peer connections ' + typeof window.RTCPeerConnection);
              for (const host of ['127.0.0.1', 'localhost'])
                await fetch('http://' + host + ':{port}/' + name, {{ mode: 'no-cors' }}).catch(() => {{}});
              await say('done');
              {next}
            }})();
            </script>"
        )
    }

    fn listen(log: Log) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buffer = [0; 4096];
                let length = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..length]).to_string();
                let path = request.split(' ').nth(1).unwrap_or_default();
                let host = request
                    .lines()
                    .find_map(|line| line.strip_prefix("Host: "))
                    .and_then(|host| host.split(':').next())
                    .unwrap_or_default();
                log.lock().unwrap().push(format!("{host} got {path}"));
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        port
    }

    pub fn run() {
        let log = Log::default();
        let port = listen(log.clone());
        let at = |path: &str| Url::parse(&format!("package://localhost/{path}")).unwrap();
        let served = log.clone();
        let app = tauri::Builder::<tauri::Wry>::new()
            .register_asynchronous_uri_scheme_protocol(
                "package",
                move |_ctx, request, responder| {
                    let path = request.uri().path().replace("%20", " ");
                    let (log, body) = (
                        served.clone(),
                        match path.as_str() {
                            "/control/" => page(port, ""),
                            "/main/" => page(port, ""),
                            "/unit/" => page(
                                port,
                                "location.href = '/elsewhere/';
                         await new Promise(wait => setTimeout(wait, 300));
                         location.href = '/unit/returned.html';",
                            ),
                            _ => String::new(),
                        },
                    );
                    let limited = path.starts_with("/main") || path.starts_with("/unit");
                    let answer = move |installed: bool| {
                        log.lock().unwrap().push(path);
                        responder.respond(
                            Response::builder()
                                .status(if installed { 200 } else { 503 })
                                .header("Content-Type", "text/html")
                                .body(body.into_bytes())
                                .unwrap(),
                        );
                    };
                    if limited {
                        webkit_network::when_installed(answer);
                    } else {
                        answer(true);
                    }
                },
            )
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();

        let handle = app.handle().clone();
        let window = |label: &str| {
            WebviewWindowBuilder::new(
                &handle,
                label,
                WebviewUrl::External(at(&format!("{label}/"))),
            )
            .build()
            .unwrap()
        };
        window("control");
        let main = window("main");
        let order = log.clone();
        main.with_webview(move |webview| {
            // SAFETY: the webview is live for the length of this callback,
            // which runs on the main thread.
            unsafe {
                let webview = &*(webview.inner() as *const objc2::runtime::AnyObject);
                webkit_network::limit(webview, None, move |installed| {
                    order.lock().unwrap().push(format!("rules {installed}"));
                    webkit_network::installed(installed);
                });
            }
        })
        .unwrap();

        // From a thread, as a command opens it.
        let (opener, closed, start) = (app.handle().clone(), log.clone(), at("unit/"));
        std::thread::spawn(move || {
            let pages = unit_window::UnitPages {
                start,
                may_navigate: Box::new(|target| target.path().starts_with("/unit/")),
                is_return: |page| page.path().ends_with("returned.html"),
            };
            let unit = unit_window::open(&opener, "unit", "Unit", pages).unwrap();
            unit.window.on_window_event(move |event| {
                if matches!(event, WindowEvent::Destroyed) {
                    closed.lock().unwrap().push("unit closed".into());
                }
            });
            unit.start().unwrap();
            for _ in 0..100 {
                std::thread::sleep(Duration::from_millis(100));
                if opener.get_webview_window("unit").is_none() {
                    break;
                }
            }
            // Anything the other pages still send.
            std::thread::sleep(Duration::from_secs(1));
            opener.exit(0);
        });

        let seen = log.clone();
        app.run_return(|_, _| {});
        let seen = seen.lock().unwrap().clone();
        println!("{seen:#?}");
        let at = |what: &str| seen.iter().position(|entry| entry == what);
        let present = |what: &str| at(what).unwrap_or_else(|| panic!("no {what:?}"));

        // A webview without the limits reaches both, so the page can tell.
        present("localhost got /control");
        present("127.0.0.1 got /control");
        present("/said/control peer connections function");
        for name in ["main", "unit"] {
            present(&format!("127.0.0.1 got /{name}"));
            present(&format!("/said/{name} peer connections undefined"));
            present(&format!("/said/{name} done"));
            assert_eq!(at(&format!("localhost got /{name}")), None);
        }
        // Nothing limited was served before the rules were in place.
        assert!(present("rules true") < present("/main/"));
        assert!(present("rules true") < present("/unit/"));
        // The window stays under its own address, and closes on return.
        assert_eq!(at("/elsewhere/"), None);
        assert!(present("/said/unit done") < present("unit closed"));
        println!("webview limits: ok");
    }
}
