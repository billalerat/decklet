//! The window of the virtual deck: an ordinary one, or a whole screen that it finds again by itself.

use std::{sync::Arc, time::Duration};

use anyhow::Result;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Url, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, async_runtime::Mutex,
};

use crate::{
    EDITOR,
    core::Core,
    model::{DeckSettings, ScreenChoice},
    screens::{self, Screen},
    server::DeckServer,
    with_data_folder,
};

pub const LABEL: &str = "deck";
/// Tells the editor whether the deck is shown.
const EVENT: &str = "deck-window";
const SIZE: LogicalSize<f64> = LogicalSize::new(640.0, 460.0);
const SMALLEST: LogicalSize<f64> = LogicalSize::new(260.0, 200.0);
const WATCH: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Window,
    Screen(Screen),
}

/// What is on screen now. The lock also keeps two changes from crossing.
#[derive(Default)]
pub struct DeckWindow(Mutex<Option<Place>>);

/// Shows or hides the deck, and remembers it for the next start.
pub async fn set_open(app: &AppHandle, is_open: bool) -> Result<()> {
    app.state::<Arc<Core>>().edit_settings(|settings| settings.deck.is_open = is_open);
    let result = sync(app).await;
    let _ = app.emit_to(EDITOR, EVENT, is_open);
    result
}

/// None puts the deck back in an ordinary window.
pub async fn set_screen(app: &AppHandle, screen: Option<ScreenChoice>) -> Result<()> {
    app.state::<Arc<Core>>().edit_settings(|settings| settings.deck.screen = screen);
    sync(app).await
}

/// Follows screens that come, go or move.
pub async fn watch(app: AppHandle) {
    let mut timer = tokio::time::interval(WATCH);
    loop {
        timer.tick().await;
        if let Err(error) = sync(&app).await {
            log::error!("deck not shown: {error:#}");
        }
    }
}

/// Where the deck belongs. None: closed, or its screen is not plugged in.
fn wanted(settings: &DeckSettings, screens: impl FnOnce() -> Vec<Screen>) -> Option<Place> {
    if !settings.is_open {
        return None;
    }
    match &settings.screen {
        None => Some(Place::Window),
        Some(choice) => screens::find(&screens(), choice).cloned().map(Place::Screen),
    }
}

/// Makes the window match the settings and the screens. Does nothing when it already does.
async fn sync(app: &AppHandle) -> Result<()> {
    let state = app.state::<DeckWindow>();
    let mut shown = state.0.lock().await;
    let wanted = wanted(&app.state::<Arc<Core>>().deck_settings(), screens::all);
    let window = app.get_webview_window(LABEL);
    if *shown == wanted && window.is_some() == wanted.is_some() {
        return Ok(());
    }
    match (&wanted, window) {
        (None, Some(window)) => window.destroy()?,
        (None, None) => {}
        (Some(place), Some(window)) => set_place(&window, place)?,
        (Some(place), None) => set_place(&build(app).await?, place)?,
    }
    *shown = wanted;
    Ok(())
}

async fn build(app: &AppHandle) -> Result<WebviewWindow> {
    let url: Url = app.state::<Mutex<DeckServer>>().lock().await.local_url().parse()?;
    let origin = url.origin();
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url))
        .title("Deck virtuel")
        .visible(false)
        .inner_size(SIZE.width, SIZE.height)
        // Like a real deck: shortcuts and text must go to the app the user is working in, so
        // clicking a key must not take the focus away from it.
        .focusable(false)
        .always_on_top(true)
        .on_navigation(move |target| target.origin() == origin);
    let window = with_data_folder(builder).build()?;
    #[cfg(windows)]
    {
        let deck = window.hwnd()?.0 as isize;
        window.with_webview(move |webview| {
            if let Err(error) = crate::touch::cover(deck, &webview.controller()) {
                log::error!("the deck does not handle touches itself: {error}");
            }
        })?;
    }
    Ok(window)
}

fn set_place(window: &WebviewWindow, place: &Place) -> Result<()> {
    let is_window = *place == Place::Window;
    window.set_decorations(is_window)?;
    window.set_shadow(is_window)?;
    window.set_resizable(is_window)?;
    window.set_skip_taskbar(!is_window)?;
    match place {
        Place::Window => {
            window.set_min_size(Some(SMALLEST))?;
            window.set_size(SIZE)?;
            window.center()?;
        }
        Place::Screen(screen) => {
            window.set_min_size(None::<LogicalSize<f64>>)?;
            // Moving to a screen with another scale makes Windows resize the window: the size comes last.
            window.set_position(PhysicalPosition::new(screen.x, screen.y))?;
            window.set_size(PhysicalSize::new(screen.width as u32, screen.height as u32))?;
        }
    }
    window.show()?;
    window.set_always_on_top(true)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_where_the_deck_belongs() {
        let (x, y, width, height) = (2560, 0, 1024, 600);
        let id = r"\\?\DISPLAY#JRP7006#5&2&UID1#{a}".to_owned();
        let screen = Screen { id, name: "Tactile".into(), x, y, width, height, is_primary: false, is_touch: true };
        let choice = ScreenChoice { id: screen.id.clone(), name: screen.name.clone() };
        let settings = |screen, is_open| DeckSettings { screen, is_open };

        assert_eq!(wanted(&settings(None, false), || unreachable!()), None);
        assert_eq!(wanted(&settings(None, true), || unreachable!()), Some(Place::Window));
        assert_eq!(wanted(&settings(Some(choice.clone()), true), Vec::new), None, "unplugged");
        let place = wanted(&settings(Some(choice), true), || vec![screen.clone()]);
        assert_eq!(place, Some(Place::Screen(screen)));
    }
}
