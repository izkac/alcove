use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder};

// Creation can be requested by desktop readiness and the search hotkey at
// once. Builders run on a worker, never inside a synchronous IPC callback.
static CREATION: Mutex<()> = Mutex::new(());

pub fn ensure(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    let _guard = CREATION.lock().map_err(|err| err.to_string())?;
    if let Some(window) = app.get_webview_window(label) {
        return Ok(window);
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == label)
        .ok_or_else(|| format!("missing window config: {label}"))?;
    let window = WebviewWindowBuilder::from_config(app, config)
        .map_err(|err| err.to_string())?
        .build()
        .map_err(|err| err.to_string())?;
    keep_off_taskbar(&window);
    Ok(window)
}

/// `skipTaskbar` removes the taskbar button once, at creation. Windows adds a
/// fresh one every time a hidden window is shown again, and the peek bar is
/// shown and hidden each time the mouse reaches the screen edge -- so the
/// taskbar's icons slid aside and back while you hovered them. A tool window
/// never gets a button, however often it is shown.
#[cfg(windows)]
fn keep_off_taskbar(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };
    let Ok(handle) = window.hwnd() else { return };
    let hwnd = HWND(handle.0 as *mut core::ffi::c_void);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let style = (style | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
    }
}

#[cfg(not(windows))]
fn keep_off_taskbar(_window: &WebviewWindow) {}

pub fn prewarm(app: &AppHandle) -> Result<(), String> {
    ensure(app, "search")?;
    ensure(app, "bar")?;
    Ok(())
}

pub fn visibility(window: &WebviewWindow, visible: bool) {
    let _ = window.eval(&format!(
        "window.__ALCOVE_VISIBLE__={visible};window.dispatchEvent(new Event('alcove-visibility'));"
    ));
}
