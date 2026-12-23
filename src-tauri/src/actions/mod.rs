//! Built-in actions. Each one reads its own settings, and returns a short message for the user.

pub mod builtin;
pub mod discord;
mod http;
mod keys;
mod launch;
mod multi;
mod navigation;
pub mod open_url;

use serde::de::DeserializeOwned;
use serde_json::json;

use crate::{
    core::Core,
    model::{ActionSettings, Key},
    pc::keys as pc,
};

/// Ok: what was done. Err: why it failed, or what is missing in the settings.
pub type ActionResult = Result<String, String>;

pub async fn execute(core: &Core, key: &Key) -> ActionResult {
    let settings = &key.settings;
    match key.action_id.as_str() {
        builtin::RUN => launch::run(parse(settings)?).await,
        builtin::OPEN_URL => open_url::run(parse(settings)?).await,
        builtin::KEYS => keys::run(parse(settings)?).await,
        builtin::HTTP => http::run(core.http(), parse(settings)?).await,
        builtin::MULTI => multi::run(core, key, parse(settings)?).await,
        builtin::TIMER => core.timers().press(key),
        builtin::TIMER_RESET => core.timers().reset(key.id),
        builtin::MONITOR => launch::task_manager().await,
        // Its sliders answer to fingers, not to a press.
        builtin::MIXER => Ok(String::new()),
        builtin::VOLUME => pc::change_volume(core.pc(), parse(settings)?).await,
        builtin::AUDIO_DEVICE => pc::change_device(core.pc(), parse(settings)?).await,
        builtin::PLAYER => pc::control_player(core.pc(), parse(settings)?).await,
        builtin::MEDIA => pc::control_media(core.pc(), parse(settings)?).await,
        builtin::PAGE => navigation::page(core, parse(settings)?),
        builtin::FOLDER => navigation::folder(core, key),
        builtin::BACK => navigation::back(core),
        builtin::PROFILE => navigation::profile(core, parse(settings)?),
        builtin::DISCORD_MUTE => discord::mute(core.discord(), parse(settings)?).await,
        builtin::DISCORD_DEAFEN => discord::deafen(core.discord(), parse(settings)?).await,
        builtin::DISCORD_CHANNEL => discord::channel(core.discord(), parse(settings)?).await,
        builtin::DISCORD_VOLUME => discord::volume(core.discord(), parse(settings)?).await,
        builtin::DISCORD_VOICE_MODE => discord::voice_mode(core.discord(), parse(settings)?).await,
        builtin::DISCORD_DEVICE => discord::device(core.discord(), parse(settings)?).await,
        builtin::DISCORD_PERSON => discord::person(core.discord(), parse(settings)?).await,
        builtin::DISCORD_SCREEN => discord::screen(core.discord(), parse(settings)?).await,
        builtin::DISCORD_CAMERA => discord::camera(core.discord()).await,
        builtin::DISCORD_SOUND => discord::sound(core.discord(), parse(settings)?).await,
        _ => Err("Le plugin de cette action n’est pas installé.".into()),
    }
}

pub fn default_settings(action_id: &str) -> ActionSettings {
    let value = match action_id {
        builtin::RUN => json!({ "mode": "app", "path": "", "args": "", "command": "" }),
        builtin::OPEN_URL => json!({ "url": "" }),
        builtin::KEYS => json!({ "mode": "shortcut", "shortcut": null, "hold": 0, "text": "", "enter": false }),
        builtin::HTTP => json!({ "method": "GET", "url": "", "headers": "", "body": "" }),
        builtin::MULTI => json!({ "mode": "sequence", "steps": [] }),
        builtin::TIMER => json!({ "kind": "timer", "seconds": 300, "sound": true }),
        builtin::MONITOR => json!({ "sensor": "all" }),
        builtin::MIXER => json!({ "channels": [
            { "target": "master" },
            { "target": "front" },
            { "target": "app", "app": "Discord.exe", "name": "Discord" },
        ] }),
        builtin::VOLUME => json!({ "target": "master", "name": "", "change": "up", "amount": 5 }),
        builtin::AUDIO_DEVICE => json!({ "side": "output", "deviceId": "", "deviceName": "", "otherId": "", "otherName": "" }),
        builtin::PLAYER => json!({ "app": "" }),
        builtin::MEDIA => json!({ "app": "", "command": "toggle" }),
        builtin::PAGE => json!({ "target": "next" }),
        builtin::PROFILE => json!({ "profileId": "" }),
        builtin::DISCORD_MUTE | builtin::DISCORD_DEAFEN | builtin::DISCORD_VOICE_MODE => json!({ "mode": "toggle" }),
        builtin::DISCORD_CHANNEL => json!({ "mode": "join", "guildId": "", "channelId": "", "channelName": "" }),
        builtin::DISCORD_VOLUME => json!({ "target": "output", "change": "up", "amount": 10 }),
        builtin::DISCORD_DEVICE => json!({ "target": "output", "deviceId": "", "deviceName": "" }),
        builtin::DISCORD_PERSON => json!({ "personId": "", "personName": "", "change": "up", "amount": 10 }),
        builtin::DISCORD_SCREEN => json!({ "source": "ask", "screen": 1 }),
        builtin::DISCORD_SOUND => json!({ "soundId": "", "soundName": "", "guildId": "" }),
        _ => json!({}),
    };
    match value {
        serde_json::Value::Object(settings) => settings,
        _ => ActionSettings::new(),
    }
}

/// The key, doing another action. Its settings only hold what the user changed.
pub fn with_action(key: Key, action_id: String, changes: ActionSettings) -> Key {
    let mut settings = default_settings(&action_id);
    settings.extend(changes);
    Key { action_id, settings, ..key }
}

/// Settings structs use defaults: a key made by an older version may lack some fields.
fn parse<T: DeserializeOwned>(settings: &ActionSettings) -> Result<T, String> {
    serde_json::from_value(settings.clone().into()).map_err(|error| format!("Réglages invalides : {error}"))
}
