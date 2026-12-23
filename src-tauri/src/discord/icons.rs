//! What Discord keys show. The names of the drawings are those of Lucide; the interface has them.

use super::{DiscordState, Link};
use crate::{
    actions::{
        builtin,
        discord::{Side, target},
    },
    model::{Display, Key, Light},
    pc::find_device,
};

pub fn display(key: &Key, state: &DiscordState) -> Display {
    let voice = state.voice.clone().unwrap_or_default();
    let is_connected = state.link == Link::Connected;
    let text = |name: &str| key.settings.get(name).and_then(|value| value.as_str()).unwrap_or_default().to_owned();
    let audio = match target(&key.settings) {
        Side::Input => (&voice.input, "mic"),
        Side::Output => (&voice.output, "volume-2"),
    };

    let person = state.people.iter().find(|person| person.id == text("personId"));
    let is_ready = match key.action_id.as_str() {
        builtin::DISCORD_PERSON => person.is_some(),
        _ => is_connected,
    };

    let is_away = !is_connected;
    let look = |symbol, light, title: String, status: String| Display { symbol: Some(symbol), light, title, status, ..Display::default() };
    let lit = |is_on: bool| if is_on { Light::On } else { Light::Off };
    let none = String::new;
    let mut display = match key.action_id.as_str() {
        builtin::DISCORD_MUTE if voice.is_silent() => look("mic-off", Light::Alert, none(), "Coupé".into()),
        builtin::DISCORD_MUTE => look("mic", Light::Off, none(), "Ouvert".into()),
        builtin::DISCORD_DEAFEN if voice.deaf => look("headphone-off", Light::Alert, none(), "Coupé".into()),
        builtin::DISCORD_DEAFEN => look("headphones", Light::Off, none(), "Actif".into()),
        builtin::DISCORD_VOLUME => look(audio.1, Light::Off, none(), format!("{:.0} %", audio.0.volume)),
        builtin::DISCORD_DEVICE => {
            let id = text("deviceId");
            let device = find_device(&audio.0.devices, |device| (&device.id, &device.name), &id, &text("deviceName"));
            let is_used = is_connected && !id.is_empty() && audio.0.device_id == device.map_or(id.as_str(), |device| &device.id);
            look(audio.1, lit(is_used), text("deviceName"), if is_used { "Utilisé".into() } else { none() })
        }
        builtin::DISCORD_CHANNEL if text("mode") == "leave" => look("phone-off", Light::Off, "Quitter".into(), none()),
        builtin::DISCORD_CHANNEL => {
            let id = text("channelId");
            let is_inside = !id.is_empty() && state.channel_id.as_deref() == Some(id.as_str());
            look("phone", lit(is_inside), text("channelName"), if is_inside { "Connecté".into() } else { none() })
        }
        builtin::DISCORD_PERSON => match person {
            Some(person) if person.mute => look("user", Light::Alert, person.name.clone(), "Muet".into()),
            Some(person) => look("user", Light::Off, person.name.clone(), format!("{:.0} %", person.volume)),
            None => look("user", Light::Off, text("personName"), none()),
        },
        builtin::DISCORD_SCREEN => {
            let screen = key.settings.get("screen").and_then(|value| value.as_u64()).unwrap_or(1);
            let title = if text("source") == "screen" { format!("Écran {screen}") } else { none() };
            let status = if state.is_sharing_screen { "En direct".into() } else { none() };
            look("screen-share", lit(state.is_sharing_screen), title, status)
        }
        builtin::DISCORD_CAMERA => {
            look("video", lit(state.is_camera_on), none(), if state.is_camera_on { "Allumée".into() } else { none() })
        }
        builtin::DISCORD_SOUND => look("music", Light::Off, text("soundName"), none()),
        _ if voice.push_to_talk => look("radio", Light::Off, none(), "Appuyer".into()),
        _ => look("audio-lines", Light::Off, none(), "Automatique".into()),
    };

    display.key_id = key.id;
    // Away, the key says so instead of showing a state it no longer knows.
    display.is_dimmed = !is_ready;
    if is_away {
        display.light = Light::Off;
        display.status = "Hors ligne".into();
    }
    display
}
