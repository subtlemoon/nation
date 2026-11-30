#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{fs, path::PathBuf};

use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{WebContext, WebViewBuilder};

const HTML: &str = include_str!("../ui/index.html");

enum UserEvent {
    Title(String),
    Quit,
}

/// Where page data lives: %APPDATA%\nation (Windows) or ~/.local/share/nation elsewhere.
fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("nation")
}

/// Write atomically so a crash mid-save never corrupts the workspace.
fn save(path: &PathBuf, data: &str) {
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, data).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

fn open_external(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

fn main() {
    let dir = data_dir();
    let _ = fs::create_dir_all(&dir);
    let db = dir.join("workspace.json");

    let initial = fs::read_to_string(&db).unwrap_or_else(|_| "null".into());
    // JSON is valid JS, so it can be injected directly as a literal.
    let init_script = format!("window.__NATION_DATA__ = {initial};");

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("Nation")
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .with_min_inner_size(LogicalSize::new(480.0, 360.0))
        .build(&event_loop)
        .expect("failed to create window");

    let mut ctx = WebContext::new(Some(dir.join("webview")));
    let save_path = db.clone();

    let webview = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_initialization_script(init_script)
        .with_html(HTML)
        .with_devtools(cfg!(debug_assertions))
        .with_navigation_handler(|url| {
            // Keep the app on its own page; send real links to the browser.
            if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
                open_external(&url);
                return false;
            }
            true
        })
        .with_new_window_req_handler(|url, _| {
            open_external(&url);
            wry::NewWindowResponse::Deny
        })
        .with_ipc_handler(move |req| {
            let body = req.body();
            if let Some(data) = body.strip_prefix("save:") {
                save(&save_path, data);
            } else if let Some(t) = body.strip_prefix("title:") {
                let _ = proxy.send_event(UserEvent::Title(t.to_string()));
            } else if let Some(url) = body.strip_prefix("open:") {
                if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
                    open_external(url);
                }
            } else if body == "quit" {
                let _ = proxy.send_event(UserEvent::Quit);
            }
        })
        .build(&window)
        .expect("failed to create webview");

    let mut closing = false;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Title(t)) => window.set_title(&t),
            Event::UserEvent(UserEvent::Quit) => *control_flow = ControlFlow::Exit,
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                // Ask the page to flush any pending save, then quit when it replies.
                // A second close request (e.g. the page is stuck) exits immediately.
                if closing {
                    *control_flow = ControlFlow::Exit;
                } else {
                    closing = true;
                    let ok = webview
                        .evaluate_script("try{window.__nationFlush&&window.__nationFlush()}finally{window.ipc.postMessage('quit')}")
                        .is_ok();
                    if !ok {
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
            _ => {}
        }
    });
}
