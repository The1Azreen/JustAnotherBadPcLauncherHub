//! The tray icon: opens the hub, starts recently played games, and quits.
//! Closing the window leaves the hub running here, so it keeps timing games.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

const TRAY_ID: &str = "main";
/// How many recently played games the menu offers.
const RECENT: usize = 6;

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let mut tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Launcher Hub")
        .menu(&build_menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Rebuilds the menu, so its recently played games stay current.
pub fn refresh(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY_ID), build_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(app, "open", "Open Launcher Hub", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "big", "Fullscreen mode", true, None::<&str>)?)?;

    let recent = recent_games(app);
    if !recent.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        menu.append(&MenuItem::with_id(app, "recent", "Recently played", false, None::<&str>)?)?;
        for (id, title) in recent {
            // Menus treat & as an accelerator marker; double it to show one.
            let label = format!("▶ {}", title.replace('&', "&&"));
            menu.append(&MenuItem::with_id(app, format!("play:{id}"), label, true, None::<&str>)?)?;
        }
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?)?;
    Ok(menu)
}

/// The installed, playable games played most recently: (id, title).
fn recent_games(app: &AppHandle) -> Vec<(String, String)> {
    let state = app.state::<crate::AppState>();
    let mut games: Vec<_> = crate::all_games(&state)
        .into_iter()
        .filter(|g| g.installed && !g.hidden && g.last_played.is_some() && !matches!(g.launch, crate::model::Launch::None))
        .collect();
    games.sort_by_key(|g| std::cmp::Reverse(g.last_played));
    games.into_iter().take(RECENT).map(|g| (g.id, g.title)).collect()
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => show_main(app),
        "big" => {
            show_main(app);
            let _ = app.emit("enter-fullscreen", ());
        }
        "quit" => app.exit(0),
        _ => {
            if let Some(game) = id.strip_prefix("play:") {
                let message = match crate::start_game(app, game) {
                    Ok(title) => format!("▶ Launching {title}..."),
                    Err(e) => {
                        // A failure needs seeing: bring the hub up to say so.
                        show_main(app);
                        format!("⚠ {e}")
                    }
                };
                let _ = app.emit("tray-status", message);
                refresh(app);
            }
        }
    }
}

/// Shows the hub's window, restored and in front.
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
