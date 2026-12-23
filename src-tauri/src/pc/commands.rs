//! What the editor can ask about this PC, to fill its forms.

use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use super::{Choice, Side, readings::{Access, Sharing}};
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

#[derive(Serialize)]
pub struct SensorChoices {
    sensors: Vec<SensorChoice>,
    hwinfo: Sharing,
    processor: Access,
}

#[derive(Serialize)]
pub struct SensorChoice {
    id: String,
    group: String,
    name: String,
    /// Its value now.
    text: String,
}

#[tauri::command]
pub async fn get_sensors(core: State<'_, Arc<Core>>) -> Reply<SensorChoices> {
    let found = core.pc().sensors().await?;
    let choice = |reading: super::readings::Reading| SensorChoice { text: reading.text(), id: reading.id, group: reading.group, name: reading.name };
    let processor = core.pc().processor_access().await?;
    Ok(SensorChoices { processor, hwinfo: found.hwinfo, sensors: found.readings.into_iter().map(choice).collect() })
}

/// Windows asks the user for the rights of an administrator.
#[tauri::command]
pub async fn set_processor_access(core: State<'_, Arc<Core>>, enabled: bool) -> Reply {
    core.pc().set_processor_access(enabled).await?;
    if !enabled {
        // They come from the same program.
        core.edit_settings(|settings| settings.shows_frames = false);
    }
    if enabled && core.pc().processor_access().await? != Access::Ready {
        return Err("PawnIO ne peut pas lire ce processeur.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn open_driver_page() -> Reply<String> {
    crate::actions::open_url::open("https://pawnio.eu").await
}
