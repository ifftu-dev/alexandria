//! Whether the main window's content rules are in place.

use std::sync::LazyLock;
use std::time::Duration;

use tokio::sync::watch;

/// Compiling takes milliseconds. This is for a system under load.
const LONGEST_WAIT: Duration = Duration::from_secs(10);

/// Whether content is refused without the rules. On Linux they are one more
/// limit beside the page's own.
const REQUIRED: bool = !cfg!(target_os = "linux");

static INSTALLED: LazyLock<watch::Sender<Option<bool>>> =
    LazyLock::new(|| watch::Sender::new(None));

/// Records how it went on the main window.
pub fn installed(installed: bool) {
    INSTALLED.send_replace(Some(installed));
}

/// Calls `answer` with whether content may be served: at once when it is known
/// how the rules went, otherwise from another thread as soon as it is. A
/// scheme handler runs on the main thread, where WebKit reports the rules, so
/// it never waits there.
pub fn when_installed(answer: impl FnOnce(bool) + Send + 'static) {
    when(&INSTALLED, LONGEST_WAIT, REQUIRED, answer);
}

fn when(
    state: &watch::Sender<Option<bool>>,
    longest_wait: Duration,
    required: bool,
    answer: impl FnOnce(bool) + Send + 'static,
) {
    let served = move |installed: bool| {
        if required && !installed {
            log::error!("webview: content refused: the content rules are not in place");
        }
        installed || !required
    };
    let known = *state.borrow();
    if let Some(installed) = known {
        return answer(served(installed));
    }
    let state = state.clone();
    tauri::async_runtime::spawn(async move {
        let mut changes = state.subscribe();
        let wait = tokio::time::timeout(longest_wait, changes.wait_for(Option::is_some));
        // What is read holds the channel's lock: it goes with this statement.
        let installed = matches!(wait.await, Ok(Ok(known)) if *known == Some(true));
        // One wait is enough: what comes next is served at once.
        if !required
            && state.send_if_modified(|known| known.is_none() && known.replace(false).is_none())
        {
            log::error!("webview: content served: the content rules took too long");
        }
        answer(served(installed));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(60);
    const SHORT: Duration = Duration::from_millis(10);

    async fn ask(
        state: &watch::Sender<Option<bool>>,
        longest_wait: Duration,
        required: bool,
    ) -> bool {
        let (sent, answer) = tokio::sync::oneshot::channel();
        when(state, longest_wait, required, move |served| {
            sent.send(served).unwrap();
        });
        answer.await.unwrap()
    }

    #[tokio::test]
    async fn content_waits_for_the_rules_and_is_refused_without_them() {
        let state = watch::Sender::new(None);
        assert!(!ask(&state, SHORT, true).await);
        let (answer, ()) = tokio::join!(ask(&state, LONG, true), async {
            tokio::time::sleep(SHORT).await;
            state.send_replace(Some(true));
        });
        assert!(answer);
        assert!(ask(&state, LONG, true).await);
        state.send_replace(Some(false));
        assert!(!ask(&state, LONG, true).await);
    }

    #[tokio::test]
    async fn where_they_are_not_required_content_waits_once_and_is_served() {
        let state = watch::Sender::new(None);
        let started = std::time::Instant::now();
        let wait = Duration::from_millis(50);
        assert!(ask(&state, wait, false).await);
        assert!(started.elapsed() >= wait);
        assert_eq!(*state.borrow(), Some(false));
        assert!(ask(&state, LONG, false).await);

        let state = watch::Sender::new(None);
        let (answer, ()) = tokio::join!(ask(&state, LONG, false), async {
            tokio::time::sleep(SHORT).await;
            state.send_replace(Some(false));
        });
        assert!(answer);
    }
}
