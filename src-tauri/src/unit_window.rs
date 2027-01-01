//! A webview window of its own for a cmi5 unit, holding untrusted content.
//!
//! On macOS and Linux its webview gets its limits once it exists, so it opens
//! on a blank page and goes to the unit's page after they are in place. On
//! macOS, without them the window closes again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::{AppHandle, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use url::Url;

/// Where the window goes and when it has done its job.
pub struct UnitPages {
    pub start: Url,
    pub may_navigate: Box<dyn Fn(&Url) -> bool + Send>,
    pub is_return: fn(&Url) -> bool,
}

const LIMITED_FIRST: bool = cfg!(any(target_os = "macos", target_os = "linux"));

/// Opens the window. Its first page shows after [`UnitWindow::start`].
pub fn open<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    title: &str,
    pages: UnitPages,
) -> tauri::Result<UnitWindow<R>> {
    let UnitPages {
        start,
        may_navigate,
        is_return,
    } = pages;
    let started = Arc::new(AtomicBool::new(!LIMITED_FIRST));
    let first = if LIMITED_FIRST {
        Url::parse("about:blank").map_err(tauri::Error::InvalidUrl)?
    } else {
        start.clone()
    };
    let blank = first.clone();
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::External(first))
        .title(title)
        .inner_size(1024.0, 768.0)
        // The unit stays under its own launch: anywhere else would leave
        // the content policy and the bootstrap behind.
        .on_navigation({
            let started = started.clone();
            move |target| {
                if started.load(Ordering::SeqCst) {
                    may_navigate(target)
                } else {
                    *target == blank
                }
            }
        })
        .on_page_load(move |window, payload| {
            // The unit returned: its own window has done its job.
            if is_return(payload.url()) {
                let _ = window.close();
            }
        })
        .build()?;
    Ok(UnitWindow {
        window,
        start,
        started,
    })
}

/// A window that is open and not yet on its first page.
pub struct UnitWindow<R: Runtime> {
    pub window: WebviewWindow<R>,
    start: Url,
    started: Arc<AtomicBool>,
}

impl<R: Runtime> UnitWindow<R> {
    /// Limits the webview, then has it show the unit's page.
    pub fn start(self) -> tauri::Result<()> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            let app = tauri::Manager::app_handle(&self.window);
            let dev_server = crate::webkit_network::dev_server(app);
            #[cfg(target_os = "linux")]
            let store = crate::webkit_network::filter_store(app)?;
            let window = self.window.clone();
            window.with_webview(move |webview| {
                let limited = move |limited: bool| self.show(limited);
                #[cfg(target_os = "macos")]
                // SAFETY: the webview is live for the length of this callback,
                // which runs on the main thread.
                unsafe {
                    let webview = &*(webview.inner() as *const objc2::runtime::AnyObject);
                    crate::media_delegate::install(webview);
                    crate::webkit_network::limit(webview, dev_server.as_ref(), limited);
                }
                #[cfg(target_os = "linux")]
                crate::webkit_network::limit(
                    &webview.inner(),
                    dev_server.as_ref(),
                    &store,
                    limited,
                );
            })?;
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let _ = (self.start, self.started, self.window);
        Ok(())
    }

    /// Called on the main thread from inside the webview, which the window
    /// calls must not be made from.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn show(self, limited: bool) {
        tauri::async_runtime::spawn(async move {
            let shown = if limited || cfg!(target_os = "linux") {
                self.started.store(true, Ordering::SeqCst);
                self.window.navigate(self.start)
            } else {
                log::error!("cmi5 window closed: its webview could not be limited");
                self.window.close()
            };
            if let Err(e) = shown {
                log::error!("cmi5 window: {e}");
            }
        });
    }
}
