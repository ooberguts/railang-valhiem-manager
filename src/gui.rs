use crate::{dashboard, installer::Result};
use native_windows_gui as nwg;
use raw_window_handle::{HandleError, HasWindowHandle, Win32WindowHandle, WindowHandle};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::{Cell, OnceCell},
    num::NonZeroIsize,
    rc::Rc,
    sync::mpsc,
    thread,
};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

struct Host(nwg::Window);

impl HasWindowHandle for Host {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let hwnd = self
            .0
            .handle
            .hwnd()
            .and_then(|handle| NonZeroIsize::new(handle as isize))
            .ok_or(HandleError::Unavailable)?;
        // The window owns the HWND and outlives its embedded view.
        Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(hwnd).into()) })
    }
}

#[derive(Deserialize)]
struct Request {
    action: String,
    game: String,
    base: String,
    key: String,
}

enum Message {
    Browse(String),
    Progress(String),
    Done(Value),
}

fn browse(window: &nwg::Window, action: &str) -> Result<Value> {
    let mut dialog = nwg::FileDialog::default();
    let builder = nwg::FileDialog::builder();
    if action == "browseGame" {
        builder
            .title("Choose the Valheim folder")
            .action(nwg::FileDialogAction::OpenDirectory)
            .build(&mut dialog)?;
    } else {
        builder
            .title("Choose a ZIP file")
            .action(nwg::FileDialogAction::Open)
            .filters("ZIP files(*.zip)")
            .build(&mut dialog)?;
    }
    if dialog.run(Some(window)) {
        Ok(json!({ "path": dialog.get_selected_item()? }))
    } else {
        Ok(json!({}))
    }
}

fn send(view: &WebView, value: Value) {
    if let Err(error) = view.evaluate_script(&format!("window.receive({value})")) {
        nwg::error_message("Railang", &error.to_string());
    }
}

pub fn run() -> Result<()> {
    nwg::init()?;
    let resources = nwg::EmbedResource::load(None)?;
    let icon = nwg::Icon::from_embed(&resources, Some(1), None)?;
    let mut window = nwg::Window::default();
    nwg::Window::builder()
        .icon(Some(&icon))
        .size((
            1160.min(nwg::Monitor::width() - 36),
            800.min(nwg::Monitor::height() - 100),
        ))
        .center(true)
        .title("Opening Railang…")
        .flags(nwg::WindowFlags::MAIN_WINDOW | nwg::WindowFlags::VISIBLE)
        .build(&mut window)?;
    let mut notice = nwg::Notice::default();
    nwg::Notice::builder().parent(&window).build(&mut notice)?;
    let host = Rc::new(Host(window));
    let busy = Rc::new(Cell::new(false));
    let working = busy.clone();
    let (tx, rx) = mpsc::channel();
    let sender = notice.sender();
    let data = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let mut context = WebContext::new(Some(data.join("Railang Valhiem Manager/WebView")));
    // NavigateToString uses a data URL. Only allow the initial embedded page.
    let initial_load = Cell::new(true);
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_devtools(false)
        .with_navigation_handler(move |_| initial_load.replace(false))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |message| {
            let Ok(request) = serde_json::from_str::<Request>(message.body()) else {
                return;
            };
            if working.replace(true) {
                return;
            }
            let tx = tx.clone();
            // Dispatch via Notice so native modal dialogs run outside the WebView callback.
            thread::spawn(move || {
                let post = |event| {
                    if tx.send(event).is_ok() {
                        sender.notice();
                    }
                };
                if matches!(
                    request.action.as_str(),
                    "browseGame" | "browseBase" | "browseArmory"
                ) {
                    post(Message::Browse(request.action));
                    return;
                }
                let result = dashboard::request(
                    &request.action,
                    &request.game,
                    &request.base,
                    &request.key,
                    &mut |line| post(Message::Progress(line)),
                );
                post(Message::Done(
                    result.unwrap_or_else(|e| json!({"error": e.to_string()})),
                ));
            });
        });
    // Bind only the top-level window, before WebView2 creates its child windows.
    let view = Rc::new(OnceCell::<WebView>::new());
    let parent = host.clone();
    let dashboard = view.clone();
    let handler = nwg::full_bind_event_handler(&host.0.handle, move |event, data, handle| {
        match event {
            nwg::Event::OnWindowClose if handle == parent.0 => {
                if busy.get() {
                    if let nwg::EventData::OnWindowClose(close) = data {
                        close.close(false);
                    }
                    nwg::modal_info_message(
                        &parent.0,
                        "Working",
                        "Please wait for the current operation to finish.",
                    );
                } else {
                    nwg::stop_thread_dispatch();
                }
            }
            nwg::Event::OnNotice if handle == notice => {
                let Some(dashboard) = dashboard.get() else {
                    return;
                };
                for message in rx.try_iter() {
                    let result = match message {
                        Message::Progress(line) => {
                            send(dashboard, json!({"progress":line}));
                            continue;
                        }
                        Message::Browse(action) => browse(&parent.0, &action)
                            .unwrap_or_else(|error| json!({"error":error.to_string()})),
                        Message::Done(value) => value,
                    };
                    busy.set(false);
                    // Signal readiness after the first profile scan, including a missing game.
                    if result.get("rows").is_some() || result.get("error").is_some() {
                        parent.0.set_text("Railang Valhiem Manager");
                    }
                    if result["restart"] == true {
                        nwg::stop_thread_dispatch();
                    } else {
                        send(dashboard, result);
                    }
                }
            }
            _ => {}
        }
    });
    let result = builder.build(host.as_ref()).and_then(|webview| {
        let dashboard = view.get_or_init(|| webview);
        dashboard.load_html(&dashboard::html())?;
        nwg::dispatch_thread_events();
        Ok(())
    });
    nwg::unbind_event_handler(&handler);
    result.map_err(|error| {
        format!("Could not open the dashboard. Check the Microsoft Edge WebView2 Runtime. {error}")
            .into()
    })
}
