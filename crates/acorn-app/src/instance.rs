//! Single-instance handoff for Linux, where the desktop launches a new process per opened
//! URL and per click on the app's launcher. The first instance listens on
//! `$XDG_RUNTIME_DIR/<slug>.sock`; later ones send their URLs there, ask it to come forward,
//! and exit. A socket that refuses connections is stale (the owner crashed) and is replaced.
//! On macOS this is unused: LaunchServices keeps one instance and delivers URLs to it through
//! `application:openURLs:`.
//!
//! The protocol is one request per line: a URL, or `activate` followed by the second launch's
//! `XDG_ACTIVATION_TOKEN` (when it had one), which is what lets a Wayland compositor give the
//! running window focus.

use gpui_kit::{AnyWindowHandle, App};

/// A request from a later launch of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// A URL it was opened with.
    Url(String),
    /// Bring the window forward, with the activation token that launch was given, if any.
    Activate(Option<String>),
}

// The handoff runs on Linux only; elsewhere these serve the tests.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl Launch {
    fn encode(&self) -> String {
        match self {
            Launch::Url(u) => u.clone(),
            Launch::Activate(Some(t)) => format!("activate {t}"),
            Launch::Activate(None) => "activate".into(),
        }
    }

    fn decode(line: &str) -> Option<Launch> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        if line == "activate" {
            return Some(Launch::Activate(None));
        }
        if let Some(t) = line.strip_prefix("activate ") {
            return Some(Launch::Activate(Some(t.trim().to_string()).filter(|t| !t.is_empty())));
        }
        Some(Launch::Url(line.to_string()))
    }
}

pub type Incoming = Option<std::sync::mpsc::Receiver<Launch>>;

#[cfg(target_os = "linux")]
fn socket_path() -> std::path::PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(Into::into).unwrap_or_else(std::env::temp_dir);
    std::path::Path::new(&dir).join(format!("{}.sock", crate::info().slug))
}

/// Returns `None` when this launch was handed to the running instance and this process should
/// exit. Call it before the app is created, while `XDG_ACTIVATION_TOKEN` is still set.
#[cfg(target_os = "linux")]
pub fn claim_or_forward(urls: &[String]) -> Option<Incoming> {
    use std::{io::Write, os::unix::net::{UnixListener, UnixStream}};
    let path = socket_path();
    if let Ok(mut s) = UnixStream::connect(&path) {
        let token = std::env::var("XDG_ACTIVATION_TOKEN").ok().filter(|t| !t.is_empty());
        let requests = urls.iter().map(|u| Launch::Url(u.clone())).chain([Launch::Activate(token)]);
        for r in requests {
            let _ = writeln!(s, "{}", r.encode());
        }
        eprintln!("[{}] handed this launch to the running instance", crate::info().slug);
        return None;
    }
    let _ = std::fs::remove_file(&path); // stale
    let listener = UnixListener::bind(&path).expect("bind instance socket");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for conn in listener.incoming().flatten() {
            for line in std::io::BufReader::new(conn).lines().map_while(Result::ok) {
                if let Some(r) = Launch::decode(&line) {
                    let _ = tx.send(r);
                }
            }
        }
    });
    Some(Some(rx))
}

#[cfg(not(target_os = "linux"))]
pub fn claim_or_forward(_: &[String]) -> Option<Incoming> {
    Some(None)
}

/// Serves later launches: brings `window` forward when asked, and passes their URLs to
/// `on_url` on the main thread.
pub fn serve(incoming: Incoming, window: AnyWindowHandle, cx: &mut App, mut on_url: impl FnMut(String, &mut App) + 'static) {
    let Some(rx) = incoming else { return };
    let (tx, mut launches) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for r in rx {
            if tx.send(r).is_err() {
                break;
            }
        }
    });
    cx.spawn(async move |cx| {
        while let Some(launch) = launches.recv().await {
            let _ = cx.update(|cx| match launch {
                Launch::Url(u) => on_url(u, cx),
                Launch::Activate(token) => {
                    let _ = window.update(cx, |_, window, _| window.activate_window_with_token(token));
                }
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::Launch;

    #[test]
    fn requests_round_trip() {
        for r in [
            Launch::Url("zulip://login?x=1".into()),
            Launch::Activate(Some("tok-123".into())),
            Launch::Activate(None),
        ] {
            assert_eq!(Launch::decode(&r.encode()), Some(r));
        }
        assert_eq!(Launch::decode("  "), None);
    }
}
