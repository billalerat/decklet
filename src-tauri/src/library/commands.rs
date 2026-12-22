//! What the editor can ask about icons.

use std::{path::PathBuf, sync::Arc};

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use super::{Chosen, Found, Library, Pack, Query, official_packs};
use crate::{Reply, core::Core, model::Icon, pictures};

#[derive(Serialize)]
pub struct IconSources {
    packs: Vec<Pack>,
    /// Added by the user.
    folders: Vec<PathBuf>,
}

/// Reading packs takes a moment: never on the thread of the windows.
async fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Reply<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| error.to_string())
}

/// Every folder that may hold packs.
pub fn folders(core: &Core) -> Vec<PathBuf> {
    core.icon_folders().into_iter().chain(official_packs()).collect()
}

async fn sources(core: &Arc<Core>, library: &Arc<Library>) -> Reply<IconSources> {
    let (all, library) = (folders(core), Arc::clone(library));
    let packs = in_background(move || library.packs(&all)).await?;
    Ok(IconSources { packs, folders: core.icon_folders() })
}

#[tauri::command]
pub async fn search_icons(core: State<'_, Arc<Core>>, library: State<'_, Arc<Library>>, query: Query) -> Reply<Found> {
    let (folders, library) = (folders(&core), Arc::clone(&library));
    in_background(move || library.search(&folders, &query)).await
}

#[tauri::command]
pub async fn get_icon_sources(core: State<'_, Arc<Core>>, library: State<'_, Arc<Library>>) -> Reply<IconSources> {
    sources(&core, &library).await
}

/// Copies an icon in the config folder: the key keeps it even if the pack goes away.
#[tauri::command]
pub async fn use_icon(core: State<'_, Arc<Core>>, library: State<'_, Arc<Library>>, id: String) -> Reply<Chosen> {
    let (folders, library, files) = (folders(&core), Arc::clone(&library), core.files());
    in_background(move || library.choose(&folders, &files, &id).map_err(|error| format!("{error:#}"))).await?
}

/// Opens a folder picker. Returns the sources, changed or not.
#[tauri::command]
pub async fn add_icon_folder(
    app: AppHandle,
    window: WebviewWindow,
    core: State<'_, Arc<Core>>,
    library: State<'_, Arc<Library>>,
) -> Reply<IconSources> {
    let dialog = app.dialog().file().set_parent(&window).set_title("Choisir un dossier d’icônes");
    if let Some(folder) = crate::pick(dialog, crate::Picked::Folder, "icons").await? {
        core.edit_settings(|settings| {
            if !settings.icon_folders.contains(&folder) {
                settings.icon_folders.push(folder);
            }
        });
    }
    library.refresh();
    sources(&core, &library).await
}

/// Forgets a folder. Its files, and the icons already on keys, stay.
#[tauri::command]
pub async fn remove_icon_folder(core: State<'_, Arc<Core>>, library: State<'_, Arc<Library>>, folder: PathBuf) -> Reply<IconSources> {
    core.edit_settings(|settings| settings.icon_folders.retain(|other| *other != folder));
    library.refresh();
    sources(&core, &library).await
}

/// The icon of a program or a shortcut, copied in the config folder.
#[tauri::command]
pub async fn get_program_icon(core: State<'_, Arc<Core>>, path: String) -> Reply<Icon> {
    let files = core.files();
    in_background(move || pictures::program_icon(&path).and_then(|data| files.save_image(&data)).map_err(|error| format!("{error:#}"))).await?
}

/// Answers `library/<id>` and `<image file>` for the pages of the editor.
pub fn read(app: &AppHandle, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let core = app.try_state::<Arc<Core>>()?;
    match path.strip_prefix("library/") {
        Some(id) => app.try_state::<Arc<Library>>()?.read(&folders(&core), id),
        None => core.files().read_image(path),
    }
}
