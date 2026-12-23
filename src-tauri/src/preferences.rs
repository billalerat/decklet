//! Settings of the app itself, as opposed to those of the keys.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    EDITOR, Reply,
    core::Core,
    deck_window,
    model::ScreenChoice,
    screens::{self, Screen},
};

const EVENT: &str = "preferences";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    screens: Vec<Screen>,
    /// The screen the deck fills. None: an ordinary window.
    deck_screen: Option<ScreenChoice>,
    is_deck_open: bool,
    keep_running: bool,
    /// Shows the profile of the program being used.
    auto_profile: bool,
    /// Images per second, under the clock of the deck.
    shows_frames: bool,
    /// None when this copy of Decklet has its own data folder, and must not start with Windows.
    starts_with_windows: Option<bool>,
}

#[derive(Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum PreferenceChange {
    /// Id of a screen.
    DeckScreen(Option<String>),
    KeepRunning(bool),
    AutoProfile(bool),
    ShowsFrames(bool),
    StartsWithWindows(bool),
}

#[tauri::command]
pub fn get_preferences(core: State<'_, Arc<Core>>) -> Preferences {
    describe(&core)
}

#[tauri::command]
pub async fn change_preference(
    app: AppHandle,
    core: State<'_, Arc<Core>>,
    change: PreferenceChange,
) -> Reply<Preferences> {
    match change {
        PreferenceChange::DeckScreen(id) => {
            let screens = screens::all();
            let screen = match id {
                Some(id) => Some(screens.iter().find(|screen| screen.id == id).ok_or("Cet écran n’est plus branché.")?),
                None => None,
            };
            let choice = screen.map(|screen| ScreenChoice { id: screen.id.clone(), name: screen.name.clone() });
            deck_window::set_screen(&app, choice).await.map_err(|error| format!("{error:#}"))?;
        }
        PreferenceChange::KeepRunning(value) => core.edit_settings(|settings| settings.keep_running = value),
        PreferenceChange::AutoProfile(value) => core.edit_settings(|settings| settings.auto_profile = value),
        PreferenceChange::ShowsFrames(value) => {
            // Windows asks the user, the first time and after an update of the counter.
            if value && !core.pc().can_count_images().await? {
                core.pc().set_processor_access(true).await?;
            }
            core.edit_settings(|settings| settings.shows_frames = value);
        }
        PreferenceChange::StartsWithWindows(value) => startup(value)?,
    }
    Ok(describe(&core))
}

/// Shows or hides the virtual deck.
#[tauri::command]
pub async fn set_deck_open(app: AppHandle, open: bool) -> Reply {
    deck_window::set_open(&app, open).await.map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

/// Tells the editor what changed outside of it: the icon next to the clock, a screen plugged in.
pub fn publish(app: &AppHandle) {
    let _ = app.emit_to(EDITOR, EVENT, describe(&app.state::<Arc<Core>>()));
}

fn describe(core: &Core) -> Preferences {
    let deck = core.deck_settings();
    Preferences {
        screens: screens::all(),
        deck_screen: deck.screen,
        is_deck_open: deck.is_open,
        keep_running: core.keeps_running(),
        auto_profile: core.has_auto_profile(),
        shows_frames: core.shows_frames(),
        starts_with_windows: starts_with_windows(),
    }
}

#[cfg(windows)]
fn starts_with_windows() -> Option<bool> {
    crate::custom_home().is_none().then(crate::startup::is_enabled)
}

#[cfg(windows)]
fn startup(enabled: bool) -> Reply {
    if crate::custom_home().is_some() {
        return Err("Cette copie de Decklet a son propre dossier de données.".into());
    }
    crate::startup::set_enabled(enabled)
}

#[cfg(not(windows))]
fn starts_with_windows() -> Option<bool> {
    None
}

#[cfg(not(windows))]
fn startup(_: bool) -> Reply {
    Err("Disponible sous Windows seulement.".into())
}
