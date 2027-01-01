//! Help: the documentation the build came with (`docs`, built into the interface as `help/`), in a
//! window of its own. It is the same site the web has, so that what Help says is what this version does.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// The window Help is shown in. It holds no model: menu entries and files from outside are never meant for it.
pub const LABEL: &str = "help";

/// Whether an address is a page of the application itself, as the webview of each platform names them.
fn own(url: &tauri::Url) -> bool {
    url.scheme() == "tauri" || matches!(url.host_str(), Some("localhost" | "tauri.localhost"))
}

/// Show Help, in front: the window that is open already, or a new one.
pub fn show(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        return window.set_focus().map_err(|e| e.to_string());
    }
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("help/index.html".into()))
        .title(format!("{} Help", app.package_info().name))
        .inner_size(1080.0, 760.0)
        .min_inner_size(520.0, 360.0)
        // What leads out of the documentation opens in the browser; the window stays with the help.
        .on_navigation(|url| {
            if own(url) {
                return true;
            }
            if matches!(url.scheme(), "http" | "https") {
                let _ = open::that_detached(url.as_str());
            }
            false
        })
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_of_the_application_are_told_from_the_web() {
        let is = |url: &str| own(&url.parse().unwrap());
        assert!(is("tauri://localhost/help/index.html"));
        assert!(is("http://tauri.localhost/help/plugins/backend.html"));
        assert!(is("http://localhost:1420/help/"));
        assert!(!is("https://github.com/kickstage/cimlens"));
    }
}
