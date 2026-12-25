//! The window hidden to the Windows tray while a podcast plays: an icon by the clock whose menu
//! drives the window's own `<audio>` through the `tray-podcast` event.

use std::sync::Mutex;

use serde::Deserialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, Wry};

use crate::commands::CommandError;

const TRAY_ID: &str = "podcast";
const EVENT: &str = "tray-podcast";
const MAIN_WINDOW: &str = "main";
const TOOLTIP_MAX_CHARS: usize = 127;

/// What a tray menu item asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Toggle,
    Back,
    Forward,
    Open,
    Quit,
}

impl TrayAction {
    const ALL: [TrayAction; 5] = [
        Self::Toggle,
        Self::Back,
        Self::Forward,
        Self::Open,
        Self::Quit,
    ];

    /// The menu item's id, which the menu event brings back.
    fn id(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Open => "open",
            Self::Quit => "quit",
        }
    }

    /// The `tray-podcast` payload the window acts on; opening and quitting are the app's own.
    pub fn event(self) -> Option<&'static str> {
        match self {
            Self::Toggle | Self::Back | Self::Forward => Some(self.id()),
            Self::Open | Self::Quit => None,
        }
    }
}

/// The tray menu item an id names; ids are the items' own, anything else is not ours.
pub fn menu_action(id: &str) -> Option<TrayAction> {
    TrayAction::ALL.into_iter().find(|action| action.id() == id)
}

/// The play item's label as the podcast stands.
pub fn toggle_label(paused: bool) -> &'static str {
    if paused { "Играть" } else { "Пауза" }
}

/// The tooltip as Windows can show it: at most 127 characters, cut on a character boundary.
pub fn fit_tooltip(text: &str) -> String {
    text.chars().take(TOOLTIP_MAX_CHARS).collect()
}

/// The podcast as the window tells it: the tooltip it built and whether it is paused.
#[derive(Debug, Deserialize)]
pub struct TrayPodcast {
    tooltip: String,
    paused: bool,
}

/// The icon while the window is in the tray, with the play item whose label follows the podcast.
struct Shown {
    tray: TrayIcon,
    toggle: MenuItem<Wry>,
}

/// Held by the app: the icon exists only while the window is hidden to the tray.
#[derive(Default)]
pub struct TrayState(Mutex<Option<Shown>>);

/// Hides the window to the tray, with an icon told how the podcast stands; hidden again while the
/// icon is there, no second icon is made.
#[tauri::command]
pub fn hide_to_tray(
    app: AppHandle,
    state: State<'_, TrayState>,
    podcast: TrayPodcast,
) -> Result<(), CommandError> {
    let mut shown = state.0.lock().map_err(CommandError::internal)?;
    match shown.as_ref() {
        Some(icon) => tell(icon, &podcast)?,
        None => *shown = Some(show_icon(&app, &podcast)?),
    }
    main_window(&app)?.hide().map_err(CommandError::internal)
}

/// How the podcast stands now, for the tooltip and the play item; nothing to do without the icon.
#[tauri::command]
pub fn tray_podcast_state(
    state: State<'_, TrayState>,
    podcast: TrayPodcast,
) -> Result<(), CommandError> {
    let shown = state.0.lock().map_err(CommandError::internal)?;
    match shown.as_ref() {
        Some(icon) => tell(icon, &podcast),
        None => Ok(()),
    }
}

/// The window brought back to the person, from the tray too: it has something to ask.
#[tauri::command]
pub fn show_window(app: AppHandle) {
    bring_back(&app);
}

fn tell(icon: &Shown, podcast: &TrayPodcast) -> Result<(), CommandError> {
    icon.tray
        .set_tooltip(Some(fit_tooltip(&podcast.tooltip)))
        .map_err(CommandError::internal)?;
    icon.toggle
        .set_text(toggle_label(podcast.paused))
        .map_err(CommandError::internal)
}

fn show_icon(app: &AppHandle, podcast: &TrayPodcast) -> Result<Shown, CommandError> {
    let item = |action: TrayAction, text: &str| {
        MenuItem::with_id(app, action.id(), text, true, None::<&str>)
            .map_err(CommandError::internal)
    };
    let toggle = item(TrayAction::Toggle, toggle_label(podcast.paused))?;
    let back = item(TrayAction::Back, "Назад 15 с")?;
    let forward = item(TrayAction::Forward, "Вперёд 15 с")?;
    let open = item(TrayAction::Open, "Открыть LivingDocs")?;
    let quit = item(TrayAction::Quit, "Выйти")?;
    let separator = PredefinedMenuItem::separator(app).map_err(CommandError::internal)?;
    let menu = Menu::with_items(app, &[&toggle, &back, &forward, &separator, &open, &quit])
        .map_err(CommandError::internal)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(fit_tooltip(&podcast.tooltip))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                bring_back(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let tray = builder.build(app).map_err(CommandError::internal)?;
    Ok(Shown { tray, toggle })
}

fn on_menu(app: &AppHandle, id: &str) {
    let Some(action) = menu_action(id) else {
        return;
    };
    match action.event() {
        Some(payload) => {
            let _ = app.emit_to(MAIN_WINDOW, EVENT, payload);
        }
        None if action == TrayAction::Open => bring_back(app),
        None => quit(app),
    }
}

/// Closes the window as its own cross does, so it may ask about edits not saved first; the app ends
/// with its only window.
fn quit(app: &AppHandle) {
    let asked = main_window(app).is_ok_and(|window| window.close().is_ok());
    if !asked {
        app.exit(0);
    }
}

/// The window back on screen and the icon gone with it.
fn bring_back(app: &AppHandle) {
    if let Ok(window) = main_window(app) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    let state = app.state::<TrayState>();
    if let Ok(mut shown) = state.0.lock() {
        *shown = None;
    }
    let _ = app.remove_tray_by_id(TRAY_ID);
}

fn main_window(app: &AppHandle) -> Result<tauri::WebviewWindow, CommandError> {
    app.get_webview_window(MAIN_WINDOW)
        .ok_or_else(|| CommandError::internal("окно LivingDocs не найдено"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_items_name_their_actions_and_nothing_else() {
        assert_eq!(menu_action("toggle"), Some(TrayAction::Toggle));
        assert_eq!(menu_action("back"), Some(TrayAction::Back));
        assert_eq!(menu_action("forward"), Some(TrayAction::Forward));
        assert_eq!(menu_action("open"), Some(TrayAction::Open));
        assert_eq!(menu_action("quit"), Some(TrayAction::Quit));
        assert_eq!(menu_action("Toggle"), None);
        assert_eq!(menu_action(""), None);
    }

    #[test]
    fn only_the_playback_items_reach_the_window() {
        assert_eq!(TrayAction::Toggle.event(), Some("toggle"));
        assert_eq!(TrayAction::Back.event(), Some("back"));
        assert_eq!(TrayAction::Forward.event(), Some("forward"));
        assert_eq!(TrayAction::Open.event(), None);
        assert_eq!(TrayAction::Quit.event(), None);
    }

    #[test]
    fn the_play_item_offers_what_the_podcast_is_not_doing() {
        assert_eq!(toggle_label(false), "Пауза");
        assert_eq!(toggle_label(true), "Играть");
    }

    #[test]
    fn a_tooltip_is_kept_within_what_windows_shows() {
        let short = "LivingDocs · Подкаст 3:12 / 18:42 · на паузе";
        assert_eq!(fit_tooltip(short), short);

        let long = "Подкаст ".repeat(30);
        let fitted = fit_tooltip(&long);
        assert_eq!(fitted.chars().count(), 127);
        assert!(long.starts_with(&fitted));
    }
}
