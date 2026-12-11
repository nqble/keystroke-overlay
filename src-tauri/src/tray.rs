//! System-tray icon + menu, and the quick actions behind it (also callable from the settings window). The Show menu's
//! toggles are in input_kinds.rs.

use crate::server::{self, Shared};
use crate::settings;
use crate::state::{announce, obs_url, port_of, sync_tray, AppState, TrayItems};
use crate::tray_words::{word, Worded};
use crate::window::{open_settings_async, open_settings_tab};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{
    CheckMenuItem, CheckMenuItemBuilder, IsMenuItem, Menu, MenuBuilder, MenuItemBuilder, Submenu, SubmenuBuilder,
};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt as _;

/// When restarting the server on a new port fails (the old listener may not have let go yet), wait this long and try again.
const TRAY_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(100);

// ---------------------------------------------------------------- quick actions
pub fn toggle_pause_inner(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let now = !st.shared.bus.paused.load(Ordering::Relaxed);
    st.shared.bus.set_paused(now);
    announce(app);
    sync_tray(app);
    crate::debug::log(format!("overlay {}", if now { "paused" } else { "resumed" }));
    now
}

pub fn set_layout_inner(app: &AppHandle, id: &str) -> Result<(), String> {
    crate::debug::detail(format!("layout set to {id}"));
    let st = app.state::<AppState>();
    if !server::layouts(&st.shared.paths).iter().any(|l| l["id"] == id) {
        return Err(format!("Unknown layout: {id}"));
    }
    {
        let mut current_settings = st.shared.settings.write().unwrap();
        current_settings["layout"]["id"] = json!(id);
        settings::save(&st.shared.paths.settings(), &current_settings).map_err(|e| e.to_string())?;
    }
    announce(app);
    sync_tray(app);
    Ok(())
}

/// Draws a small orange dot (with a dark ring so it stays visible on any taskbar) in the top right corner of an RGBA
/// icon.
pub fn badge_rgba(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let (cx, cy, radius) = (w as f32 * 0.76, h as f32 * 0.24, w as f32 * 0.21);
    let mut blend = |x: u32, y: u32, color: [u8; 3], cover: f32| {
        let i = ((y * w + x) * 4) as usize;
        let alpha = cover.clamp(0.0, 1.0);
        for channel in 0..3 {
            out[i + channel] = (out[i + channel] as f32 * (1.0 - alpha) + color[channel] as f32 * alpha) as u8;
        }
        out[i + 3] = out[i + 3].max((alpha * 255.0) as u8);
    };
    for y in 0..h {
        for x in 0..w {
            let distance = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let ring = (radius * 1.3 - distance + 0.5).clamp(0.0, 1.0); // soft edge, about one pixel wide
            if ring > 0.0 {
                blend(x, y, [26, 29, 38], ring);
            }
            let dot = (radius - distance + 0.5).clamp(0.0, 1.0);
            if dot > 0.0 {
                blend(x, y, [255, 138, 0], dot);
            }
        }
    }
    out
}

/// Shows or hides the update indicator: an orange dot on the tray icon and an "Update available" entry at the top of
/// the menu.
/// The tray lock is released before touching the tray itself: those calls hop to the main thread, and the main thread
/// may be waiting for the same lock (a tray click), which would freeze the app.
pub fn set_update_badge(app: &AppHandle, available: bool) {
    let st = app.state::<AppState>();
    let (tray, menu, item, icon) = {
        let mut guard = st.tray.lock().unwrap();
        let Some(tray_items) = guard.as_mut() else { return };
        if tray_items.update_shown == available {
            return;
        }
        tray_items.update_shown = available;
        (
            tray_items.tray.clone(),
            tray_items.menu.clone(),
            tray_items.update_item.clone(),
            if available {
                tray_items.icon_badged.clone()
            } else {
                tray_items.icon.clone()
            },
        )
    };
    crate::debug::detail(format!(
        "tray update indicator {}",
        if available { "shown" } else { "hidden" }
    ));
    // The orange update dot needs color, so with it the icon is not a template (only macOS has templates)
    let _ = if available {
        tray.set_icon(Some(icon))
    } else {
        tray.set_icon_templated(Some(crate::platform::tray_icon(&icon)))
    };
    let _ = tray.set_tooltip(Some(tooltip_for(available)));
    if available {
        let _ = menu.insert(&item, 0);
    } else {
        let _ = menu.remove(&item);
    }
}

/// The tray icon's tooltip, with or without an update waiting.
fn tooltip_for(update_available: bool) -> String {
    if update_available {
        format!("{}: update available", crate::app_info::NAME)
    } else {
        crate::app_info::NAME.to_string()
    }
}

/// How big the Debug tab's picture of the tray icon is, in pixels (the icon itself may be much larger).
const PREVIEW_SIZE: u32 = 48;

/// What the tray shows right now, for the Debug tab and the tests, which can't see the real tray: whether the update
/// indicator is on, the tooltip, the menu's first entry, and the icon itself as a small RGBA picture.
pub fn indicator_state(app: &AppHandle) -> serde_json::Value {
    let st = app.state::<AppState>();
    // Copy what is needed and let go of the lock before asking the menu (same lock rule as set_update_badge).
    let (shown, menu, preview) = {
        let guard = st.tray.lock().unwrap();
        let Some(tray_items) = guard.as_ref() else {
            return json!({ "ready": false });
        };
        let shown = tray_items.update_shown;
        // The same picture set_update_badge gives the tray (a Mac shows its own template icon without the dot).
        let icon = if shown {
            tray_items.icon_badged.clone()
        } else {
            crate::platform::tray_icon(&tray_items.icon)
        };
        let preview = shrink_rgba(icon.rgba(), icon.width(), icon.height(), PREVIEW_SIZE);
        (shown, tray_items.menu.clone(), preview)
    };
    let first_entry = menu.items().ok().and_then(|items| {
        items
            .first()
            .and_then(|item| item.as_menuitem().and_then(|entry| entry.text().ok()))
    });
    json!({
        "ready": true,
        "updateShown": shown,
        "tooltip": tooltip_for(shown),
        "firstMenuEntry": first_entry,
        "preview": { "size": PREVIEW_SIZE, "rgba": preview },
    })
}

/// A square RGBA picture shrunk to `size` × `size` by picking the nearest pixel (enough to see the dot).
fn shrink_rgba(rgba: &[u8], w: u32, h: u32, size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let from = (((y * h / size) * w + x * w / size) * 4) as usize;
            out.extend_from_slice(&rgba[from..from + 4]);
        }
    }
    out
}

/// Rebuilds the tray's Layout list after a layout was created or deleted (same lock rule as above).
pub fn refresh_tray_layouts(app: &AppHandle) {
    let st = app.state::<AppState>();
    let cur = st.shared.settings.read().unwrap()["layout"]["id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let (submenu, old) = {
        let mut guard = st.tray.lock().unwrap();
        let Some(tray_items) = guard.as_mut() else { return };
        (tray_items.layout_menu.clone(), std::mem::take(&mut tray_items.layouts))
    };
    for (_, old_item) in &old {
        let _ = submenu.remove(old_item);
    }
    let mut fresh = Vec::new();
    let all = server::layouts(&st.shared.paths);
    let order = st.shared.settings.read().unwrap()["layout"]["order"].clone();
    // the same layouts, in the same order, as the Layout tab (layout_order.rs)
    for layout in crate::layout_order::shown_in_order(&all, &order) {
        let id = layout["id"].as_str().unwrap_or("").to_string();
        let name = layout["name"].as_str().unwrap_or(&id).to_string();
        if let Ok(item) = CheckMenuItemBuilder::with_id(format!("layout:{id}"), name)
            .checked(id == cur)
            .build(app)
        {
            let _ = submenu.append(&item);
            fresh.push((id, item));
        }
    }
    let mut guard = st.tray.lock().unwrap();
    if let Some(tray_items) = guard.as_mut() {
        tray_items.layouts = fresh;
    }
}

/// Stops the overlay server and starts it again on the same port. The old listener needs a moment to
/// release the port, so binding is retried briefly (up to 4 s). That wait blocks the calling thread, so every caller
/// runs this on its own thread or in `spawn_blocking`, never on the main thread or an async task.
pub fn restart_server_inner(app: &AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    let port = port_of(&st.shared);
    if let Some(old) = st.server.lock().unwrap().take() {
        old.stop();
    }
    let mut last = String::new();
    for _ in 0..40 {
        match server::start(st.shared.clone(), port) {
            Ok(handle) => {
                *st.server.lock().unwrap() = Some(handle);
                *st.server_error.lock().unwrap() = None;
                crate::debug::log(format!("server running on port {port}"));
                let _ = app.emit("settings-changed", ());
                return Ok(());
            }
            Err(e) => {
                last = e;
                std::thread::sleep(TRAY_RETRY_DELAY);
            }
        }
    }
    crate::debug::log(format!("server could not start on port {port}: {last}"));
    *st.server_error.lock().unwrap() = Some(last.clone());
    let _ = app.emit("settings-changed", ());
    open_settings_async(app); // make the problem visible
    Err(last)
}

// ---------------------------------------------------------------- the tray itself
/// The menu pieces the app keeps after start-up, to tick the checkmarks and show the update entry later.
struct TrayMenu {
    menu: Menu<tauri::Wry>,
    pause: CheckMenuItem<tauri::Wry>,
    layouts: Vec<(String, CheckMenuItem<tauri::Wry>)>,
    layout_menu: Submenu<tauri::Wry>,
    shown: CheckItems,
    worded: Vec<(&'static str, Worded)>,
}

/// Check items by name: the Layout and Show menus.
type CheckItems = Vec<(String, CheckMenuItem<tauri::Wry>)>;

/// The Show menu's inputs (input_kinds.rs), each also the id of its word (tray_words.rs). The same choice as the eye
/// button.
const SHOWN_INPUTS: [&str; 3] = ["keyboard", "mouse", "controller"];

/// The right-click menu: Open settings, Copy OBS URL, Pause, the Show and Layout submenus, Restart server and Quit, in
/// the settings window's language (tray_words.rs). Plain construction: no lock is held and no thread is started here.
fn build_menu(app: &tauri::App, shared: &Shared) -> tauri::Result<TrayMenu> {
    let current = shared.settings.read().unwrap().clone();
    let item = |id: &'static str| MenuItemBuilder::with_id(id, word(&current, id)).build(app);
    let pause_item = CheckMenuItemBuilder::with_id("pause", word(&current, "pause"))
        .checked(false)
        .build(app)?;
    let (layout_items, layout_menu) = build_layout_menu(app, shared, &current)?;
    let (shown, show_menu) = build_show_menu(app, &current)?;
    let (open, copy, restart, quit) = (item("open")?, item("copy")?, item("restart")?, item("quit")?);
    let menu = MenuBuilder::new(app)
        .items(&[&open, &copy])
        .separator()
        .items(&[
            &pause_item as &dyn IsMenuItem<tauri::Wry>,
            &show_menu,
            &layout_menu,
            &restart,
        ])
        .separator()
        .item(&quit)
        .build()?;
    let mut worded = vec![
        ("open", Worded::Item(open)),
        ("copy", Worded::Item(copy)),
        ("pause", Worded::Check(pause_item.clone())),
        ("show", Worded::Menu(show_menu)),
        ("layout", Worded::Menu(layout_menu.clone())),
        ("restart", Worded::Item(restart)),
        ("quit", Worded::Item(quit)),
    ];
    worded.extend(
        SHOWN_INPUTS
            .iter()
            .zip(&shown)
            .map(|(id, (_, entry))| (*id, Worded::Check(entry.clone()))),
    );
    Ok(TrayMenu {
        menu,
        pause: pause_item,
        layouts: layout_items,
        layout_menu,
        shown,
        worded,
    })
}

/// The Layout submenu: every layout by name, the current one ticked.
fn build_layout_menu(
    app: &tauri::App,
    shared: &Shared,
    current: &Value,
) -> tauri::Result<(CheckItems, Submenu<tauri::Wry>)> {
    let cur_layout = current["layout"]["id"].as_str().unwrap_or("").to_string();
    let mut layout_items: CheckItems = Vec::new();
    for layout in server::layouts(&shared.paths) {
        let id = layout["id"].as_str().unwrap_or("").to_string();
        let name = layout["name"].as_str().unwrap_or(&id).to_string();
        let item = CheckMenuItemBuilder::with_id(format!("layout:{id}"), name)
            .checked(id == cur_layout)
            .build(app)?;
        layout_items.push((id, item));
    }
    let refs: Vec<&dyn IsMenuItem<tauri::Wry>> = layout_items
        .iter()
        .map(|(_, i)| i as &dyn IsMenuItem<tauri::Wry>)
        .collect();
    let layout_menu = SubmenuBuilder::new(app, word(current, "layout")).items(&refs).build()?;
    Ok((layout_items, layout_menu))
}

/// The Show submenu: Keyboard, Mouse and Controller, ticked while shown on the selected layout, unavailable while that
/// input is off. sync_tray keeps them current.
fn build_show_menu(app: &tauri::App, current: &Value) -> tauri::Result<(CheckItems, Submenu<tauri::Wry>)> {
    let mut items = Vec::new();
    for kind in SHOWN_INPUTS {
        let enabled = crate::input_kinds::input_enabled(current, kind);
        let item = CheckMenuItemBuilder::with_id(format!("show:{kind}"), word(current, kind))
            .enabled(enabled)
            .checked(enabled && crate::input_kinds::input_shown(current, kind))
            .build(app)?;
        items.push((kind.to_string(), item));
    }
    let refs: Vec<&dyn IsMenuItem<tauri::Wry>> = items.iter().map(|(_, i)| i as &dyn IsMenuItem<tauri::Wry>).collect();
    let menu = SubmenuBuilder::new(app, word(current, "show")).items(&refs).build()?;
    Ok((items, menu))
}

/// The tray icon, and a copy of it with the orange "update available" dot.
fn build_icons(app: &tauri::App) -> (Image<'static>, Image<'static>) {
    let icon = app.default_window_icon().unwrap().clone();
    let icon_badged = Image::new_owned(
        badge_rgba(icon.rgba(), icon.width(), icon.height()),
        icon.width(),
        icon.height(),
    );
    (icon.to_owned(), icon_badged) // an owned copy: the app only lends the window icon
}

/// Makes the tray icon and its menu at start-up, says what each click does, and stores the pieces in the app state.
pub fn build(app: &tauri::App, shared: Arc<Shared>) -> tauri::Result<()> {
    let TrayMenu {
        menu,
        pause: pause_item,
        layouts: layout_items,
        layout_menu,
        shown,
        mut worded,
    } = build_menu(app, &shared)?;
    let (icon, icon_badged) = build_icons(app);
    let update_item =
        MenuItemBuilder::with_id("update", word(&shared.settings.read().unwrap(), "update")).build(app)?;
    worded.push(("update", Worded::Item(update_item.clone())));

    let tray = TrayIconBuilder::new()
        .icon_templated(crate::platform::tray_icon(&icon))
        .tooltip(crate::app_info::NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, ev| {
            let id = ev.id().as_ref().to_string();
            match id.as_str() {
                "open" => open_settings_async(app),
                "copy" => {
                    let _ = app.clipboard().write_text(obs_url(&shared));
                }
                "pause" => {
                    toggle_pause_inner(app);
                }
                "restart" => {
                    let app_handle = app.clone();
                    std::thread::spawn(move || {
                        let _ = restart_server_inner(&app_handle);
                    });
                }
                "update" => open_settings_tab(app, "general"),
                "quit" => app.exit(0),
                other => {
                    if let Some(kind) = other.strip_prefix("show:") {
                        if crate::input_kinds::toggle_input_inner(app, kind).is_err() {
                            sync_tray(app);
                        }
                    } else if let Some(layout_id) = other.strip_prefix("layout:") {
                        if set_layout_inner(app, layout_id).is_err() {
                            sync_tray(app);
                        }
                    }
                }
            }
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                open_settings_async(tray.app_handle());
            }
        })
        .build(app)?;
    *app.state::<AppState>().tray.lock().unwrap() = Some(TrayItems {
        pause: pause_item,
        layouts: layout_items,
        layout_menu,
        shown,
        menu,
        update_item,
        update_shown: false,
        icon: icon.to_owned(),
        icon_badged,
        tray,
        worded,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{badge_rgba, shrink_rgba};

    #[test]
    fn a_shrunk_picture_keeps_the_corner_it_came_from() {
        let mut rgba = vec![0u8; 4 * 4 * 4];
        for (x, y) in [(2, 0), (3, 0), (2, 1), (3, 1)] {
            let at = (y * 4 + x) * 4;
            rgba[at..at + 4].copy_from_slice(&[255, 138, 0, 255]); // the top right quarter is orange
        }
        let small = shrink_rgba(&rgba, 4, 4, 2);
        assert_eq!(small.len(), 2 * 2 * 4);
        assert_eq!(&small[4..8], &[255, 138, 0, 255], "the top right stays top right");
        assert_eq!(&small[0..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn badge_paints_an_orange_dot_top_right_and_leaves_the_rest() {
        let (w, h) = (64u32, 64u32);
        let base = vec![40u8; (w * h * 4) as usize];
        let out = badge_rgba(&base, w, h);
        let px = |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [out[i], out[i + 1], out[i + 2]]
        };
        assert_eq!(px((w as f32 * 0.76) as u32, (h as f32 * 0.24) as u32), [255, 138, 0]);
        assert_eq!(px(2, h - 3), [40, 40, 40]);
        assert_eq!(out.len(), base.len());
    }
}
