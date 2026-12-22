use serde::Deserialize;
use uuid::Uuid;

use super::ActionResult;
use crate::{
    core::Core,
    model::{Command, Key},
    store::folder_page,
};

#[derive(Deserialize)]
pub struct PageSettings {
    /// "next", "previous", or a page id.
    #[serde(default = "next")]
    target: String,
}

fn next() -> String {
    "next".into()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSettings {
    #[serde(default)]
    profile_id: String,
}

pub fn page(core: &Core, settings: PageSettings) -> ActionResult {
    let page_id = match settings.target.as_str() {
        "next" => core.neighbour_page(true),
        "previous" => core.neighbour_page(false),
        id => id.parse().map_err(|_| "Choisis une page.")?,
    };
    show(core, page_id)
}

pub fn folder(core: &Core, key: &Key) -> ActionResult {
    show(core, folder_page(key).ok_or("Dossier introuvable.")?)
}

pub fn back(core: &Core) -> ActionResult {
    show(core, core.parent_page().ok_or("Cette page n’est pas dans un dossier.")?)
}

pub fn profile(core: &Core, settings: ProfileSettings) -> ActionResult {
    let profile_id = settings.profile_id.parse().map_err(|_| "Choisis un profil.")?;
    core.dispatch(Command::ProfileActivate { profile_id })?;
    Ok("Profil affiché.".into())
}

fn show(core: &Core, page_id: Uuid) -> ActionResult {
    core.dispatch(Command::PageActivate { page_id })?;
    Ok("Page affichée.".into())
}
