use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use super::ActionResult;
use crate::{discord::Discord, model::ActionSettings, pc::find_device};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Switch {
    #[default]
    Toggle,
    On,
    Off,
}

impl Switch {
    fn apply(self, current: bool) -> bool {
        match self {
            Self::Toggle => !current,
            Self::On => true,
            Self::Off => false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Input,
    #[default]
    Output,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
        }
    }

    /// Discord amplifies the sound up to 200 %, but not the microphone.
    fn max_volume(self) -> f64 {
        match self {
            Self::Input => 100.0,
            Self::Output => 200.0,
        }
    }
}

pub fn target(settings: &ActionSettings) -> Side {
    settings.get("target").and_then(|side| serde_json::from_value(side.clone()).ok()).unwrap_or_default()
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SwitchSettings {
    mode: Switch,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VolumeChange {
    #[default]
    Up,
    Down,
    Set,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct VolumeSettings {
    target: Side,
    change: VolumeChange,
    amount: f64,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DeviceSettings {
    target: Side,
    device_id: String,
    device_name: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChannelSettings {
    /// "join" or "leave".
    mode: String,
    channel_id: String,
}

pub async fn mute(discord: &Discord, settings: SwitchSettings) -> ActionResult {
    let _turn = discord.turn.lock().await;
    let voice = discord.voice()?;
    let mute = settings.mode.apply(voice.is_silent());
    // As in Discord itself, turning the microphone on also turns the sound back on.
    let change = if !mute && voice.deaf { json!({ "mute": false, "deaf": false }) } else { json!({ "mute": mute }) };
    discord.set_voice(change).await?;
    Ok(if mute { "Micro coupé." } else { "Micro activé." }.into())
}

pub async fn deafen(discord: &Discord, settings: SwitchSettings) -> ActionResult {
    let _turn = discord.turn.lock().await;
    let deaf = settings.mode.apply(discord.voice()?.deaf);
    discord.set_voice(json!({ "deaf": deaf })).await?;
    Ok(if deaf { "Son coupé." } else { "Son activé." }.into())
}

pub async fn voice_mode(discord: &Discord, settings: SwitchSettings) -> ActionResult {
    let _turn = discord.turn.lock().await;
    let push_to_talk = settings.mode.apply(discord.voice()?.push_to_talk);
    let mode = if push_to_talk { "PUSH_TO_TALK" } else { "VOICE_ACTIVITY" };
    discord.set_voice(json!({ "mode": { "type": mode } })).await?;
    Ok(if push_to_talk { "Appuyer pour parler." } else { "Détection de la voix." }.into())
}

pub async fn volume(discord: &Discord, settings: VolumeSettings) -> ActionResult {
    let _turn = discord.turn.lock().await;
    let voice = discord.voice()?;
    let side = settings.target;
    let current = match side {
        Side::Input => voice.input.volume,
        Side::Output => voice.output.volume,
    };
    let wanted = match settings.change {
        VolumeChange::Up => current + settings.amount,
        VolumeChange::Down => current - settings.amount,
        VolumeChange::Set => settings.amount,
    };
    if !wanted.is_finite() {
        return Err("Indique un volume.".into());
    }
    let volume = wanted.round().clamp(0.0, side.max_volume());
    discord.set_voice(audio(side, "volume", volume.into())).await?;
    Ok(format!("Volume : {volume:.0} %."))
}

pub async fn device(discord: &Discord, settings: DeviceSettings) -> ActionResult {
    if settings.device_id.is_empty() {
        return Err("Choisis un périphérique.".into());
    }
    let _turn = discord.turn.lock().await;
    let voice = discord.voice()?;
    let devices = match settings.target {
        Side::Input => &voice.input.devices,
        Side::Output => &voice.output.devices,
    };
    let device = find_device(devices, |device| (&device.id, &device.name), &settings.device_id, &settings.device_name);
    let device = device.ok_or("Ce périphérique n’est pas branché.")?;
    discord.set_voice(audio(settings.target, "device_id", device.id.clone().into())).await?;
    Ok(format!("Périphérique : {}.", device.name))
}

pub async fn channel(discord: &Discord, settings: ChannelSettings) -> ActionResult {
    let _turn = discord.turn.lock().await;
    discord.voice()?; // explains why Discord is not available
    let current = discord.state().channel_id;
    if settings.mode == "leave" {
        if current.is_none() {
            return Err("Tu n’es dans aucun salon vocal.".into());
        }
        discord.request("SELECT_VOICE_CHANNEL", json!({ "channel_id": null })).await?;
        return Ok("Salon quitté.".into());
    }
    if settings.channel_id.is_empty() {
        return Err("Choisis un salon vocal.".into());
    }
    if current.as_ref() == Some(&settings.channel_id) {
        discord.request("SELECT_VOICE_CHANNEL", json!({ "channel_id": null })).await?;
        return Ok("Salon quitté.".into());
    }
    // Pressing the key is the user's agreement to be moved from another channel.
    let arguments = json!({ "channel_id": settings.channel_id, "force": current.is_some() });
    discord.request("SELECT_VOICE_CHANNEL", arguments).await?;
    Ok("Salon rejoint.".into())
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PersonChange {
    #[default]
    Up,
    Down,
    Set,
    Mute,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PersonSettings {
    person_id: String,
    person_name: String,
    change: PersonChange,
    amount: f64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct ScreenSettings {
    /// "ask" lets the user choose in Discord, "screen" shares a whole screen, and "front" the
    /// last application used.
    source: String,
    /// From 1.
    screen: usize,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SoundSettings {
    sound_id: String,
    guild_id: String,
}

const SHARING_TIMEOUT: Duration = Duration::from_secs(5);
const NOT_ALLOWED: &str = "Decklet n’y est pas encore autorisé : clique sur « Autoriser » dans les réglages de la touche.";

pub async fn person(discord: &Discord, settings: PersonSettings) -> ActionResult {
    if settings.person_id.is_empty() {
        return Err("Choisis une personne.".into());
    }
    let _turn = discord.turn.lock().await;
    discord.voice()?;
    let state = discord.state();
    let person = state.people.iter().find(|person| person.id == settings.person_id);
    let person = person.ok_or_else(|| format!("{} n’est pas dans ton salon vocal.", settings.person_name))?;
    let wanted = match settings.change {
        PersonChange::Up => person.volume + settings.amount,
        PersonChange::Down => person.volume - settings.amount,
        PersonChange::Set => settings.amount,
        PersonChange::Mute => {
            discord.set_person(&person.id, json!({ "mute": !person.mute })).await?;
            return Ok(format!("{} : {}.", person.name, if person.mute { "son activé" } else { "son coupé" }));
        }
    };
    if !wanted.is_finite() {
        return Err("Indique un volume.".into());
    }
    let volume = wanted.round().clamp(0.0, 200.0) as u32;
    discord.set_person(&person.id, json!({ "volume": volume })).await?;
    Ok(format!("{} : {volume} %.", person.name))
}

pub async fn screen(discord: &Discord, settings: ScreenSettings) -> ActionResult {
    let _turn = discord.turn.lock().await;
    discord.voice()?;
    let state = discord.state();
    if !state.can_share_screen {
        return Err(NOT_ALLOWED.into());
    }
    if state.is_sharing_screen {
        discord.request("TOGGLE_SCREENSHARE", json!({})).await?;
        return Ok("Partage arrêté.".into());
    }
    if state.channel_id.is_none() {
        return Err("Rejoins d’abord un salon vocal.".into());
    }
    match settings.source.as_str() {
        "front" => share_application(discord).await,
        "screen" => share_screen(discord, settings.screen).await,
        _ => {
            discord.request("TOGGLE_SCREENSHARE", json!({})).await?;
            Ok("Choisis quoi partager dans Discord.".into())
        }
    }
}

/// Shares the last application used, Decklet and Discord aside.
async fn share_application(discord: &Discord) -> ActionResult {
    let application = platform::last_application().ok_or("Aucune application ouverte à partager.")?;
    let title: String = application.title.chars().take(40).collect();
    discord.request("TOGGLE_SCREENSHARE", json!({ "pid": application.process })).await?;
    if discord.wait_for_sharing(SHARING_TIMEOUT).await {
        return Ok(format!("Partage de « {title} »."));
    }
    Err(format!("Discord n’a pas confirmé le partage de « {title} ». Essaie plutôt « Écran »."))
}

/// Opens the sharing window of Discord and chooses the screen in it.
async fn share_screen(discord: &Discord, number: usize) -> ActionResult {
    let number = number.max(1);
    let count = screen_count();
    if number > count {
        return Err(format!("L’écran {number} n’est pas branché : ce PC en a {count}."));
    }
    discord.request("TOGGLE_SCREENSHARE", json!({})).await?;
    platform::choose_screen(number).await?;
    discord.wait_for_sharing(SHARING_TIMEOUT).await;
    Ok(format!("Partage de l’écran {number}."))
}

pub fn screen_count() -> usize {
    platform::screen_count()
}

pub async fn camera(discord: &Discord) -> ActionResult {
    let _turn = discord.turn.lock().await;
    discord.voice()?;
    let state = discord.state();
    if !state.can_use_camera {
        return Err(NOT_ALLOWED.into());
    }
    if !state.is_camera_on && state.channel_id.is_none() {
        return Err("Rejoins d’abord un salon vocal.".into());
    }
    discord.request("TOGGLE_VIDEO", json!({})).await?;
    Ok(if state.is_camera_on { "Caméra coupée." } else { "Caméra demandée." }.into())
}

pub async fn sound(discord: &Discord, settings: SoundSettings) -> ActionResult {
    if settings.sound_id.is_empty() {
        return Err("Choisis un son.".into());
    }
    discord.voice()?;
    if discord.state().channel_id.is_none() {
        return Err("Rejoins d’abord un salon vocal.".into());
    }
    let arguments = json!({ "guild_id": settings.guild_id, "sound_id": settings.sound_id });
    discord.request("PLAY_SOUNDBOARD_SOUND", arguments).await?;
    Ok("Son joué.".into())
}

#[cfg(windows)]
mod platform {
    use crate::{
        discord::picker,
        windows_list::{self, OpenWindow},
    };

    pub use crate::windows_list::screen_count;

    fn is_discord(process: u32) -> bool {
        // The end-to-end tests use another window. Not compiled in release builds.
        #[cfg(debug_assertions)]
        if let Ok(test) = std::env::var("DECKLET_PICKER_PROCESS") {
            return test == process.to_string();
        }
        let name = windows_list::program_name(process);
        name.is_some_and(|name| matches!(name.as_str(), "Discord.exe" | "DiscordPTB.exe" | "DiscordCanary.exe"))
    }

    pub fn last_application() -> Option<OpenWindow> {
        windows_list::last_application(is_discord)
    }

    pub async fn choose_screen(number: usize) -> Result<(), String> {
        let choice = tokio::task::spawn_blocking(move || picker::choose_screen(number, is_discord));
        let outcome = choice.await.map_err(|error| error.to_string())??;
        match outcome {
            picker::Outcome { chosen: true, .. } => Ok(()),
            picker::Outcome { found_window: true, .. } => {
                Err(format!("L’écran {number} n’est pas dans la liste de Discord : choisis-le toi-même."))
            }
            _ => Err("La fenêtre de partage de Discord ne s’est pas ouverte.".into()),
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub struct OpenWindow {
        pub process: u32,
        pub title: String,
    }

    pub fn last_application() -> Option<OpenWindow> {
        None
    }

    pub fn screen_count() -> usize {
        1
    }

    pub async fn choose_screen(_number: usize) -> Result<(), String> {
        Err("Le choix direct de l’écran n’existe que sous Windows.".into())
    }
}

fn audio(side: Side, name: &str, value: Value) -> Value {
    json!({ side.name(): { name: value } })
}
