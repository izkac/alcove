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
    guard_taskbar_style(&window, true);
    Ok(window)
}

/// `skipTaskbar` removes the taskbar button once, at creation. Windows adds a
/// fresh one every time a hidden window is shown again, and the peek bar is
/// shown and hidden each time the mouse reaches the screen edge -- so the
/// taskbar's icons slid aside and back while you hovered them. A tool window
/// never gets a button, however often it is shown.
///
/// Setting the style once is not enough: tao rewrites the whole extended style
/// from its own flags on every show, hide or focus change, which quietly
/// dropped the tool-window bit after a few uses of search. So the window keeps
/// it itself, by vetting every style change before it lands.
///
/// tao also gives every window it creates without an owner WS_EX_APPWINDOW,
/// which *forces* a taskbar button -- even after Explorer's icon host becomes
/// the desk's owner. That flag is always stripped. `tool` additionally makes
/// the window a tool window, for the bar and search, which have no owner.
/// The desk passes false: owned while attached it gets no button, and
/// detached into an ordinary window it still gets the usual one.
#[cfg(windows)]
pub fn guard_taskbar_style(window: &WebviewWindow, tool: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::SetWindowSubclass;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE,
    };
    let Ok(handle) = window.hwnd() else { return };
    let raw = handle.0 as isize;
    // A window can only be subclassed from the thread that owns it.
    let _ = window.run_on_main_thread(move || {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(taskbar_style_guard), TOOL_SUBCLASS, tool as usize);
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, off_taskbar(style, tool) as isize);
        }
    });
}

#[cfg(windows)]
const TOOL_SUBCLASS: usize = 0xA1C1;

/// App window off always; tool window on when asked.
fn off_taskbar(style: u32, tool: bool) -> u32 {
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_APPWINDOW: u32 = 0x0004_0000;
    let style = style & !WS_EX_APPWINDOW;
    if tool {
        style | WS_EX_TOOLWINDOW
    } else {
        style
    }
}

#[cfg(windows)]
unsafe extern "system" fn taskbar_style_guard(
    hwnd: windows::Win32::Foundation::HWND,
    message: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    tool: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, STYLESTRUCT, WM_STYLECHANGING};
    if message == WM_STYLECHANGING && wparam.0 as i32 == GWL_EXSTYLE.0 {
        let change = &mut *(lparam.0 as *mut STYLESTRUCT);
        change.styleNew = off_taskbar(change.styleNew, tool != 0);
    }
    windows::Win32::UI::Shell::DefSubclassProc(hwnd, message, wparam, lparam)
}

#[cfg(not(windows))]
pub fn guard_taskbar_style(_window: &WebviewWindow, _tool: bool) {}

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

#[cfg(test)]
mod tests {
    #[test]
    fn style_rewrite_keeps_the_window_off_the_taskbar() {
        // What tao writes on a show: WINDOWEDGE | ACCEPTFILES | APPWINDOW | TOPMOST.
        let tao = 0x0000_0100 | 0x0000_0010 | 0x0004_0000 | 0x0000_0008;
        let kept = super::off_taskbar(tao, true);
        assert_eq!(kept & 0x0000_0080, 0x0000_0080, "tool window bit");
        assert_eq!(kept & 0x0004_0000, 0, "app window bit");
        assert_eq!(kept & 0x0000_0008, 0x0000_0008, "topmost untouched");
        let desk = super::off_taskbar(tao, false);
        assert_eq!(desk & 0x0000_0080, 0, "a desk is not a tool window");
        assert_eq!(desk & 0x0004_0000, 0, "nor forced onto the taskbar");
    }
}
