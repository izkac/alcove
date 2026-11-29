mod autostart;
mod auxiliary;
mod crash;
mod desktop;
mod desktop_events;
mod folder_search;
mod harvest;
mod icon_cache;
mod persist;
mod removable;
mod search;
mod taskbar;
mod update;
mod wallpaper_cache;
mod watch;
mod work;

use desktop::DesktopState;
use tauri::{Manager, WebviewWindow};

#[tauri::command]
fn attach_to_desktop(
    window: WebviewWindow,
    state: tauri::State<'_, DesktopState>,
) -> Result<bool, String> {
    desktop::attach(&window, &state)?;
    Ok(true)
}

#[tauri::command]
fn detach_from_desktop(
    window: WebviewWindow,
    state: tauri::State<'_, DesktopState>,
) -> Result<bool, String> {
    desktop::detach(&window, &state)?;
    Ok(false)
}

#[tauri::command]
fn desktop_attached(state: tauri::State<'_, DesktopState>) -> bool {
    state.attached()
}

#[tauri::command]
async fn list_desktop_icons() -> Result<Vec<harvest::HarvestedIcon>, String> {
    let _desktop = work::DESKTOP.lock().await;
    work::run(&work::LISTINGS, harvest::list_icons).await?
}

#[tauri::command]
async fn list_folder_icons(
    path: String,
    refresh: Option<bool>,
) -> Result<Vec<harvest::HarvestedIcon>, String> {
    work::folder(path, refresh.unwrap_or(false)).await
}

/// Blocking thread, not the main one. Extracting an icon is COM per file and the
/// launcher asks for one per row it draws, so on the main thread a fresh list of
/// results stalled the Windows message pump — which is felt as the typing itself
/// going sluggish.
#[tauri::command]
async fn shell_icon(target: String) -> Result<String, String> {
    work::run(&work::ICONS, move || harvest::shell_icon(&target)).await?
}

/// Walks the disk and fires while the user is still typing, so it goes on a
/// blocking thread rather than an async worker. It was on a worker, where up to
/// 600ms of sync disk I/O per keystroke starved every other command — icons and
/// thumbnails included — which is most of what "the launcher is slow" felt like.
#[tauri::command]
async fn search_folders(
    window: WebviewWindow,
    jobs: tauri::State<'_, work::SearchJobs>,
    roots: Vec<String>,
    query: String,
    limit: usize,
    session: u64,
    generation: u64,
) -> Result<Vec<harvest::HarvestedIcon>, String> {
    let cancelled = jobs.begin(window.label(), session, generation);
    work::run(&work::SEARCHES, move || {
        harvest::search_folder(&roots, &query, limit.min(100), &cancelled)
    })
    .await
}

#[tauri::command]
fn cancel_search(
    window: WebviewWindow,
    jobs: tauri::State<'_, work::SearchJobs>,
    session: u64,
    generation: u64,
) {
    jobs.cancel(window.label(), session, generation);
}

#[tauri::command]
fn start_search_session(window: WebviewWindow, jobs: tauri::State<'_, work::SearchJobs>) -> u64 {
    jobs.session(window.label())
}

#[tauri::command]
fn reveal_desktop_item(path: String) -> Result<(), String> {
    harvest::reveal_item(&path)
}

/// Async so a cold PDF/video thumbnail extraction runs off the main thread —
/// this fires on every selection change and must never stall the desktop.
#[tauri::command]
async fn thumbnail(path: String) -> Result<Option<String>, String> {
    work::run(&work::THUMBNAILS, move || {
        harvest::thumb_data_url(std::path::Path::new(&path))
    })
    .await?
}

#[tauri::command]
fn list_known_folders() -> Vec<harvest::KnownFolder> {
    harvest::known_folders()
}

#[tauri::command]
async fn pick_folder(_window: WebviewWindow) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| harvest::pick_folder(0))
        .await
        .map_err(|err| err.to_string())?
}

/// Blocking thread, not the main one. A drive spinning up from standby, or a
/// card reader with nothing in the slot, can take its time answering.
#[tauri::command]
async fn list_removable_drives() -> Result<Vec<removable::RemovableDrive>, String> {
    tauri::async_runtime::spawn_blocking(removable::list)
        .await
        .map_err(|err| err.to_string())
}

/// Blocking thread for the same reason as `list_removable_drives` — locking
/// and dismounting a volume is synchronous I/O that can stall waiting on the
/// device.
#[tauri::command]
async fn eject_drive(root: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || removable::eject(&root))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
fn open_desktop_item(path: String, args: Option<String>) -> Result<(), String> {
    harvest::open_item_with(&path, args.as_deref())
}

#[tauri::command]
fn recycle_bin() -> Result<harvest::RecycleBin, String> {
    harvest::recycle_bin()
}

#[tauri::command]
fn show_recycle_bin_menu(window: WebviewWindow, x: i32, y: i32) -> Result<(), String> {
    let hwnd = window
        .hwnd()
        .map(|handle| handle.0 as isize)
        .map_err(|err| err.to_string())?;
    // The webview reports CSS pixels; TrackPopupMenu places in physical ones.
    // On a 150% display the menu opened at two-thirds of the click position.
    let scale = window.scale_factor().unwrap_or(1.0);
    let x = (f64::from(x) * scale).round() as i32;
    let y = (f64::from(y) * scale).round() as i32;
    window
        .run_on_main_thread(move || {
            if let Err(err) = harvest::popup_recycle_bin_menu(hwnd, x, y) {
                log::warn!("recycle bin menu: {err}");
            }
        })
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn empty_recycle_bin() -> Result<(), String> {
    harvest::empty_recycle_bin()
}

#[tauri::command]
fn recycle_bin_properties() -> Result<(), String> {
    harvest::recycle_bin_properties()
}

#[tauri::command]
fn paste_into_folder(window: WebviewWindow, dest: Option<String>) -> Result<(), String> {
    let hwnd = window
        .hwnd()
        .map(|handle| handle.0 as isize)
        .map_err(|err| err.to_string())?;
    let (tx, rx) = std::sync::mpsc::channel();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(harvest::paste_into(hwnd, dest.as_deref()));
        })
        .map_err(|err| err.to_string())?;
    rx.recv().map_err(|err| err.to_string())?
}

#[tauri::command]
fn recycle_desktop_items(window: WebviewWindow, paths: Vec<String>) -> Result<(), String> {
    let hwnd = window
        .hwnd()
        .map(|handle| handle.0 as isize)
        .map_err(|err| err.to_string())?;
    let (tx, rx) = std::sync::mpsc::channel();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(harvest::recycle_paths(hwnd, &paths));
        })
        .map_err(|err| err.to_string())?;
    rx.recv().map_err(|err| err.to_string())?
}

/// Blocking thread: decoding a 60-megapixel wallpaper and shrinking it to the
/// desk must not stall the message pump.
#[tauri::command]
async fn desktop_background(width: u32, height: u32) -> Result<harvest::DesktopBackground, String> {
    tauri::async_runtime::spawn_blocking(move || harvest::desktop_background(width, height))
        .await
        .map_err(|err| err.to_string())?
}

/// Unused by the UI: `IFileOpenDialog::Show` access-violates in comdlg32 while
/// Explorer's desktop view is hidden. The in-app picture picker sets wallpaper
/// through `set_wallpaper` instead. Kept for the helper CLI.
#[tauri::command]
async fn pick_wallpaper() -> Result<Option<String>, String> {
    crash::breadcrumb("pick_wallpaper: helper process");
    tauri::async_runtime::spawn_blocking(|| harvest::pick_image(0))
        .await
        .map_err(|err| err.to_string())?
}

/// Blocking thread, not the main one. Windows answers only once Explorer has
/// converted the picture, which takes seconds for a large photo, and on the
/// main thread that froze the whole desk: it looked as if nothing happened.
#[tauri::command]
async fn set_wallpaper(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || harvest::set_wallpaper(&path))
        .await
        .map_err(|err| err.to_string())?
}

/// `color` is CSS "#rrggbb"; anything else is refused rather than guessed at.
#[tauri::command]
async fn set_wallpaper_color(color: String) -> Result<(), String> {
    let hex = color.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(format!("not a colour: {color}"));
    }
    let rgb = u32::from_str_radix(hex, 16).map_err(|err| err.to_string())?;
    tauri::async_runtime::spawn_blocking(move || harvest::set_wallpaper_color(rgb))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
fn set_windows_taskbar_hidden(
    app: tauri::AppHandle,
    state: tauri::State<'_, DesktopState>,
    hidden: bool,
) -> Result<bool, String> {
    let now_hidden = taskbar::set_taskbar_autohide(hidden)?;
    // The work area changes when the taskbar reservation goes away; re-cover it.
    std::thread::sleep(std::time::Duration::from_millis(250));
    let _ = desktop::recover_all(&app, &state);
    Ok(now_hidden)
}

#[tauri::command]
fn windows_taskbar_hidden() -> bool {
    taskbar::taskbar_autohidden()
}

#[tauri::command]
async fn list_running_windows(window: WebviewWindow) -> Result<Vec<taskbar::RunningApp>, String> {
    if matches!(window.label(), "bar" | "search") && !window.is_visible().unwrap_or(false) {
        return Ok(Vec::new());
    }
    work::run(&work::APPLICATIONS, taskbar::list_running).await?
}

#[tauri::command]
fn activate_window(hwnd: isize) -> Result<(), String> {
    taskbar::activate(hwnd)
}

#[tauri::command]
fn this_desk(window: WebviewWindow) -> Result<desktop::DeskInfo, String> {
    desktop::this_desk(&window)
}

#[tauri::command]
fn list_desks(app: tauri::AppHandle) -> Result<Vec<desktop::DeskInfo>, String> {
    desktop::list_desks(&app)
}

#[tauri::command]
fn desk_hit(app: tauri::AppHandle) -> Option<desktop::DeskHit> {
    desktop::desk_hit(&app)
}

#[tauri::command]
fn focus_desktop(app: tauri::AppHandle) -> Result<(), String> {
    for (label, window) in app.webview_windows() {
        if label != "main" && !label.starts_with("desk-") {
            continue;
        }
        let _ = window.show();
        let _ = window.unminimize();
    }
    Ok(())
}

#[tauri::command]
async fn show_search_window(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || search::show(&app))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn prewarm_auxiliary(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || auxiliary::prewarm(&app))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
fn window_visible(window: WebviewWindow) -> bool {
    window.is_visible().unwrap_or(false)
}

#[tauri::command]
fn search_hotkey() -> search::SearchHotkey {
    search::hotkey()
}

#[tauri::command]
fn set_search_hotkey(choice: String) -> Result<search::SearchHotkey, String> {
    search::set_hotkey(&choice)
}

#[tauri::command]
fn hide_search_window(app: tauri::AppHandle) -> Result<(), String> {
    search::hide(&app)
}

#[tauri::command]
fn autostart_enabled() -> bool {
    autostart::is_enabled()
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<bool, String> {
    if enabled {
        autostart::enable()?;
    } else {
        autostart::disable()?;
    }
    Ok(autostart::is_enabled())
}

/// The newer version on the release feed, or null when we are current or
/// offline. Never errors: a failed check must not become a popup.
#[tauri::command]
async fn update_available(app: tauri::AppHandle) -> Option<String> {
    update::check(&app).await
}

#[tauri::command]
async fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    update::install(&app).await
}

/// Moves when the Desktop folder changes. The frontend re-reads the Desktop
/// whenever this differs from what it last saw, which is how a file saved by
/// some other program finds its way in without a restart.
#[tauri::command]
fn desktop_revision() -> u64 {
    watch::revision()
}

#[tauri::command]
async fn load_desktop_state(
    writer: tauri::State<'_, persist::Writer>,
) -> Result<Option<String>, String> {
    writer.load().await
}

#[tauri::command]
async fn save_desktop_state(
    writer: tauri::State<'_, persist::Writer>,
    json: String,
) -> Result<(), String> {
    writer.save(json).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    crash::install();
    harvest::maybe_run_cli_picker();

    #[cfg(all(windows, not(debug_assertions)))]
    if !autostart::claim_singleton() {
        return;
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(DesktopState::default())
        .manage(work::SearchJobs::default())
        .invoke_handler(tauri::generate_handler![
            attach_to_desktop,
            detach_from_desktop,
            desktop_attached,
            list_desktop_icons,
            list_folder_icons,
            list_known_folders,
            shell_icon,
            thumbnail,
            pick_folder,
            list_removable_drives,
            eject_drive,
            open_desktop_item,
            recycle_bin,
            show_recycle_bin_menu,
            empty_recycle_bin,
            recycle_bin_properties,
            paste_into_folder,
            recycle_desktop_items,
            desktop_background,
            pick_wallpaper,
            set_wallpaper,
            set_wallpaper_color,
            set_windows_taskbar_hidden,
            windows_taskbar_hidden,
            list_running_windows,
            activate_window,
            focus_desktop,
            search_folders,
            cancel_search,
            start_search_session,
            reveal_desktop_item,
            show_search_window,
            prewarm_auxiliary,
            window_visible,
            hide_search_window,
            search_hotkey,
            set_search_hotkey,
            autostart_enabled,
            set_autostart,
            this_desk,
            list_desks,
            desk_hit,
            desktop_revision,
            load_desktop_state,
            save_desktop_state,
            update_available,
            install_update,
        ])
        .setup(|app| {
            app.manage(persist::Writer::new(app.handle())?);
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }

            // A killed or crashed run leaves Explorer's icons hidden and nothing
            // on screen to say why. Put them back before we hide them again.
            if persist::desktop_left_hidden(app.handle()) {
                log::warn!("previous run left the desktop icons hidden; restoring");
                desktop::repair_hidden_desktop();
                persist::mark_desktop_hidden(app.handle(), false);
            }

            if let Some(main) = app.get_webview_window("main") {
                let _ = main.hide();
                let state = app.state::<DesktopState>();
                let _ = desktop::prepare(&main, &state);
            }

            watch::spawn();
            desktop::spawn_emergency_hotkey(app.handle().clone());
            taskbar::spawn_bar_peek(app.handle().clone());
            search::spawn_hotkey(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window
                    .app_handle()
                    .state::<work::SearchJobs>()
                    .remove(window.label());
            }
            if window.label() == "search" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                    if let Some(webview) = window.app_handle().get_webview_window("search") {
                        auxiliary::visibility(&webview, false);
                    }
                }
                return;
            }
            if window.label().starts_with("desk-") {
                return;
            }
            if window.label() != "main" {
                return;
            }
            if matches!(
                event,
                tauri::WindowEvent::Destroyed | tauri::WindowEvent::CloseRequested { .. }
            ) {
                let handle = window.app_handle();
                if let Some(webview) = handle.get_webview_window("main") {
                    let state = handle.state::<DesktopState>();
                    let _ = desktop::detach(&webview, &state);
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|handle, event| {
            // Second net under on_window_event: a quit that never destroys the
            // main window must still hand the desktop back.
            if matches!(event, tauri::RunEvent::Exit) {
                if let Err(err) = handle.state::<persist::Writer>().flush() {
                    log::error!("could not flush desktop state on exit: {err}");
                }
                if let Some(main) = handle.get_webview_window("main") {
                    let state = handle.state::<DesktopState>();
                    let _ = desktop::detach(&main, &state);
                }
            }
        });
}
