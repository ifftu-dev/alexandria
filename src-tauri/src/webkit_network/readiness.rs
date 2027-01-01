//! Whether the main window's content rules are in place.

use std::sync::LazyLock;
use std::time::Duration;

use tokio::sync::watch;

/// Compiling takes milliseconds. This is for a system under load.
const LONGEST_WAIT: Duration = Duration::from_secs(10);

static INSTALLED: LazyLock<watch::Sender<Option<bool>>> =
    LazyLock::new(|| watch::Sender::new(None));

/// Records how it went on the main window.
pub fn installed(installed: bool) {
    INSTALLED.send_replace(Some(installed));
}

/// Calls `answer` with whether the rules are in place: at once when that is
/// known, otherwise from another thread as soon as it is. A scheme handler
/// runs on the main thread, where WebKit reports the rules, so it never waits
/// there.
pub fn when_installed(answer: impl FnOnce(bool) + Send + 'static) {
    when(&INSTALLED, LONGEST_WAIT, answer);
}

fn when(
    state: &watch::Sender<Option<bool>>,
    longest_wait: Duration,
    answer: impl FnOnce(bool) + Send + 'static,
) {
    let refused = || log::error!("webview: content refused: the content rules are not in place");
    let known = *state.borrow();
    if let Some(installed) = known {
        if !installed {
            refused();
        }
        return answer(installed);
    }
    let mut state = state.subscribe();
    tauri::async_runtime::spawn(async move {
        let known = tokio::time::timeout(longest_wait, state.wait_for(Option::is_some)).await;
        let installed = matches!(known, Ok(Ok(known)) if *known == Some(true));
        if !installed {
            refused();
        }
        answer(installed);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn ask(state: &watch::Sender<Option<bool>>, longest_wait: Duration) -> bool {
        let (sent, answer) = tokio::sync::oneshot::channel();
        when(state, longest_wait, move |installed| {
            sent.send(installed).unwrap();
        });
        answer.await.unwrap()
    }

    #[tokio::test]
    async fn content_waits_for_the_rules_and_is_refused_without_them() {
        let long = Duration::from_secs(60);
        let state = watch::Sender::new(None);
        assert!(!ask(&state, Duration::from_millis(10)).await);
        let (answer, ()) = tokio::join!(ask(&state, long), async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            state.send_replace(Some(true));
        });
        assert!(answer);
        assert!(ask(&state, long).await);
        state.send_replace(Some(false));
        assert!(!ask(&state, long).await);
    }
}
