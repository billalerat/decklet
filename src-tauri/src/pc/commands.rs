//! What the editor can ask about this PC, to fill its forms.

use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use super::{Choice, Side};
use crate::{Reply, core::Core};

#[derive(Serialize)]
pub struct SoundChoices {
    outputs: Vec<Choice>,
    inputs: Vec<Choice>,
    /// Programs that make sound now.
    apps: Vec<Choice>,
    /// Programs that play music now. Windows only gives an identifier: the interface makes a name of it.
    players: Vec<String>,
}

#[tauri::command]
pub async fn get_sound_choices(core: State<'_, Arc<Core>>) -> Reply<SoundChoices> {
    let pc = core.pc();
    Ok(SoundChoices {
        outputs: pc.devices(Side::Output).await?,
        inputs: pc.devices(Side::Input).await?,
        apps: pc.sound_apps().await?,
        players: pc.players().await?.into_iter().map(|player| player.app).collect(),
    })
}
