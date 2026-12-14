//! Earthquack: a live map of the planet's earthquakes.
//!
//! Rust owns everything that matters: the network, validation, the
//! projection from latitude/longitude to the screen, and the coastline
//! geometry. The webview in `ui/` only draws what it is given.

pub mod feed;
pub mod geography;
mod poller;
pub mod projection;

use feed::Feed;
use poller::{Poller, Snapshot, Status};
use serde::Serialize;
use std::sync::{Arc, OnceLock};
use tauri::{ipc::Response, AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

type PollerState<'a> = State<'a, Arc<Poller>>;

/// The base map never changes, so it is serialised to JSON once and the same
/// string is handed over on every call.
#[tauri::command]
fn get_map() -> Response {
    static JSON: OnceLock<String> = OnceLock::new();
    let json = JSON.get_or_init(|| serde_json::to_string(geography::map_geometry()).expect("map serialises"));
    Response::new(json.clone())
}

#[derive(Serialize)]
struct Current {
    snapshot: Option<Snapshot>,
    status: Status,
}

/// What the UI asks for on start-up, so it doesn't depend on catching the
/// first `quakes` event.
#[tauri::command]
fn get_snapshot(poller: PollerState<'_>) -> Current {
    let (snapshot, status) = poller.current();
    Current { snapshot, status }
}

/// `feed` is deserialised into the `Feed` enum, so anything other than
/// "hour", "day", "week" or "month" is rejected before this body runs.
#[tauri::command]
fn set_feed(app: AppHandle, poller: PollerState<'_>, feed: Feed) {
    poller.set_feed(&app, feed);
}

#[tauri::command]
fn refresh_now(poller: PollerState<'_>) {
    poller.refresh();
}

/// Opens the USGS event page in the default browser. The webview passes an
/// id, never a URL; the id must be one we are currently showing, and the URL
/// is rebuilt here from a fixed https prefix.
#[tauri::command]
fn open_event(poller: PollerState<'_>, id: String) -> Result<(), String> {
    if !poller.knows(&id) {
        return Err("That earthquake is no longer in the feed".into());
    }
    let url = feed::event_page(&id).ok_or("That earthquake id isn't valid")?;
    open::that_detached(url).map_err(|_| "Couldn't open your web browser".to_string())
}

/// The only pages the window may show are the app's own bundled files.
/// `tauri://localhost` on macOS, `http(s)://tauri.localhost` on Windows.
fn is_app_url(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let poller = Arc::new(Poller::new(Feed::Day));
            app.manage(poller.clone());

            let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Earthquack")
                .inner_size(1280.0, 800.0)
                .min_inner_size(900.0, 580.0)
                .center()
                .on_navigation(is_app_url);

            #[cfg(target_os = "macos")]
            let builder = builder
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true)
                .traffic_light_position(tauri::LogicalPosition::new(20.0, 24.0));

            builder.build()?;

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move { poller.run(handle).await });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_map, get_snapshot, set_feed, refresh_now, open_event])
        .run(tauri::generate_context!())
        .expect("error while running Earthquack");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bundled_pages_are_navigable() {
        let ok = ["tauri://localhost/index.html", "http://tauri.localhost/", "https://tauri.localhost/x"];
        let bad = [
            "https://earthquake.usgs.gov/",
            "https://tauri.localhost.evil.com/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "tauri://evil/",
        ];
        for u in ok {
            assert!(is_app_url(&u.parse().unwrap()), "{u}");
        }
        for u in bad {
            assert!(!is_app_url(&u.parse().unwrap()), "{u}");
        }
    }
}
