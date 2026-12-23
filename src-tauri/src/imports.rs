//! What the editor can bring in from the official software.

use std::{path::PathBuf, sync::Arc};

use serde::Serialize;
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use crate::{
    Picked, Reply,
    core::Core,
    elgato::{self, Imported},
    model::Position,
    pc::Choice,
};

/// What was imported, to tell the user.
#[derive(Serialize)]
pub struct Report {
    /// Name of the profile. None for a single key.
    profile: Option<String>,
    count: usize,
    /// Names of the actions that Decklet does not have.
    missing: Vec<String>,
}

#[tauri::command]
pub async fn get_elgato_profiles() -> Reply<Vec<Choice>> {
    tauri::async_runtime::spawn_blocking(|| {
        elgato::installed().into_iter().map(|(folder, name)| Choice { id: folder.to_string_lossy().into_owned(), name }).collect()
    })
    .await
    .map_err(|error| error.to_string())
}

/// `id` comes from `get_elgato_profiles`.
#[tauri::command]
pub async fn import_elgato_profile(core: State<'_, Arc<Core>>, id: String) -> Reply<Report> {
    let known = elgato::installed().into_iter().find(|(folder, _)| folder.to_string_lossy() == id);
    let (folder, _) = known.ok_or("Ce profil n’existe plus.")?;
    import_profile(&core, folder).await
}

/// Opens a file picker. A profile becomes a new profile, a key goes to the given cell. None when cancelled.
#[tauri::command]
pub async fn import_file(
    app: AppHandle,
    window: WebviewWindow,
    core: State<'_, Arc<Core>>,
    page_id: Uuid,
    position: Option<Position>,
) -> Reply<Option<Report>> {
    let dialog = app.dialog().file().set_parent(&window).set_title("Choisir un profil ou une touche");
    let dialog = dialog.add_filter("Stream Deck", &["streamDeckProfile", "streamDeckAction"]);
    let Some(path) = crate::pick(dialog, Picked::File, "import.streamDeckProfile").await? else { return Ok(None) };
    if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("streamDeckAction")) {
        let position = position.ok_or("Sélectionne d’abord la case où mettre cette touche.")?;
        let files = core.files();
        let Imported { content, count, missing } = read(move || elgato::read_key(&path, &files)).await?;
        core.import_key(content, page_id, position)?;
        return Ok(Some(Report { profile: None, count, missing: missing.into_iter().collect() }));
    }
    import_profile(&core, path).await.map(Some)
}

async fn import_profile(core: &Arc<Core>, path: PathBuf) -> Reply<Report> {
    let files = core.files();
    let Imported { content, count, missing } = read(move || elgato::read_profile(&path, &files)).await?;
    let profile = Some(content.name.clone());
    core.import_profile(content);
    Ok(Report { profile, count, missing: missing.into_iter().collect() })
}

async fn read<T: Send + 'static>(work: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Reply<T> {
    let result = tauri::async_runtime::spawn_blocking(work).await.map_err(|error| error.to_string())?;
    result.map_err(|error| format!("{error:#}"))
}

/// Programs with a window, to link a profile to one of them.
#[tauri::command]
pub async fn get_applications() -> Reply<Vec<Choice>> {
    #[cfg(windows)]
    let find = || crate::windows_list::applications().into_iter().map(|(id, name)| Choice { id, name }).collect();
    #[cfg(not(windows))]
    let find = Vec::new;
    tauri::async_runtime::spawn_blocking(find).await.map_err(|error| error.to_string())
}
