//! What Discord keys show. Shapes from Lucide (https://lucide.dev, ISC licence).

use base64::{Engine, prelude::BASE64_STANDARD};

use super::{DiscordState, Link};
use crate::{
    actions::{
        builtin,
        discord::{Side, target},
    },
    model::{Display, Key},
};

const WHITE: &str = "#ffffff";
const RED: &str = "#ff6b6b";
const GREEN: &str = "#5fd38d";

const MIC: &str = r#"<path d="M12 19v3"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><rect x="9" y="2" width="6" height="13" rx="3"/>"#;
const MIC_OFF: &str = r#"<path d="M12 19v3"/><path d="M15 9.34V5a3 3 0 0 0-5.68-1.33"/><path d="M16.95 16.95A7 7 0 0 1 5 12v-2"/><path d="M18.89 13.23A7 7 0 0 0 19 12v-2"/><path d="m2 2 20 20"/><path d="M9 9v3a3 3 0 0 0 5.12 2.12"/>"#;
const HEADPHONES: &str = r#"<path d="M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3"/>"#;
const HEADPHONES_OFF: &str = r#"<path d="M21 14h-1.343"/><path d="M9.128 3.47A9 9 0 0 1 21 12v3.343"/><path d="m2 2 20 20"/><path d="M20.414 20.414A2 2 0 0 1 19 21h-1a2 2 0 0 1-2-2v-3"/><path d="M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 2.636-6.364"/>"#;
const SPEAKER: &str = r#"<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/><path d="M19.364 18.364a9 9 0 0 0 0-12.728"/>"#;
const PHONE: &str = r#"<path d="M13 2a9 9 0 0 1 9 9"/><path d="M13 6a5 5 0 0 1 5 5"/><path d="M13.832 16.568a1 1 0 0 0 1.213-.303l.355-.465A2 2 0 0 1 17 15h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2A18 18 0 0 1 2 4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v3a2 2 0 0 1-.8 1.6l-.468.351a1 1 0 0 0-.292 1.233 14 14 0 0 0 6.392 6.384"/>"#;
const PHONE_OFF: &str = r#"<path d="M10.1 13.9a14 14 0 0 0 3.732 2.668 1 1 0 0 0 1.213-.303l.355-.465A2 2 0 0 1 17 15h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2 18 18 0 0 1-12.728-5.272"/><path d="M22 2 2 22"/><path d="M4.76 13.582A18 18 0 0 1 2 4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v3a2 2 0 0 1-.8 1.6l-.468.351a1 1 0 0 0-.292 1.233 14 14 0 0 0 .244.473"/>"#;
const RADIO: &str = r#"<path d="M16.247 7.761a6 6 0 0 1 0 8.478"/><path d="M19.075 4.933a10 10 0 0 1 0 14.134"/><path d="M4.925 19.067a10 10 0 0 1 0-14.134"/><path d="M7.753 16.239a6 6 0 0 1 0-8.478"/><circle cx="12" cy="12" r="2"/>"#;
const WAVES: &str = r#"<path d="M2 10v3"/><path d="M6 6v11"/><path d="M10 3v18"/><path d="M14 8v7"/><path d="M18 5v13"/><path d="M22 10v3"/>"#;

const PERSON: &str = r#"<circle cx="12" cy="8" r="5"/><path d="M20 21a8 8 0 0 0-16 0"/>"#;
const SCREEN: &str = r#"<path d="M13 3H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-3"/><path d="M8 21h8"/><path d="M12 17v4"/><path d="m17 8 5-5"/><path d="M17 3h5v5"/>"#;
const CAMERA: &str = r#"<path d="m16 13 5.223 3.482a.5.5 0 0 0 .777-.416V7.87a.5.5 0 0 0-.752-.432L16 10.5"/><rect x="2" y="6" width="14" height="12" rx="2"/>"#;
const MUSIC: &str = r#"<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>"#;

pub fn display(key: &Key, state: &DiscordState) -> Display {
    let voice = state.voice.clone().unwrap_or_default();
    let is_connected = state.link == Link::Connected;
    let text = |name: &str| key.settings.get(name).and_then(|value| value.as_str()).unwrap_or_default().to_owned();
    let audio = match target(&key.settings) {
        Side::Input => (&voice.input, MIC),
        Side::Output => (&voice.output, SPEAKER),
    };

    let person = state.people.iter().find(|person| person.id == text("personId"));
    let is_ready = match key.action_id.as_str() {
        builtin::DISCORD_PERSON => person.is_some(),
        _ => is_connected,
    };

    let (shape, color, title) = match key.action_id.as_str() {
        builtin::DISCORD_MUTE if voice.is_silent() => (MIC_OFF, RED, String::new()),
        builtin::DISCORD_MUTE => (MIC, WHITE, String::new()),
        builtin::DISCORD_DEAFEN if voice.deaf => (HEADPHONES_OFF, RED, String::new()),
        builtin::DISCORD_DEAFEN => (HEADPHONES, WHITE, String::new()),
        builtin::DISCORD_VOLUME if is_connected => (audio.1, WHITE, format!("{:.0} %", audio.0.volume)),
        builtin::DISCORD_VOLUME => (audio.1, WHITE, String::new()),
        builtin::DISCORD_DEVICE => {
            let id = text("deviceId");
            let is_used = is_connected && !id.is_empty() && audio.0.device_id == id;
            (audio.1, if is_used { GREEN } else { WHITE }, text("deviceName"))
        }
        builtin::DISCORD_CHANNEL if text("mode") == "leave" => {
            (PHONE_OFF, if state.channel_id.is_some() { RED } else { WHITE }, String::new())
        }
        builtin::DISCORD_CHANNEL => {
            let id = text("channelId");
            let is_inside = !id.is_empty() && state.channel_id.as_deref() == Some(id.as_str());
            (PHONE, if is_inside { GREEN } else { WHITE }, text("channelName"))
        }
        builtin::DISCORD_PERSON => match person {
            Some(person) if person.mute => (PERSON, RED, person.name.clone()),
            Some(person) => (PERSON, WHITE, format!("{}\n{:.0} %", person.name, person.volume)),
            None => (PERSON, WHITE, text("personName")),
        },
        builtin::DISCORD_SCREEN => {
            let screen = key.settings.get("screen").and_then(|value| value.as_u64()).unwrap_or(1);
            let title = if text("source") == "screen" { format!("Écran {screen}") } else { String::new() };
            (SCREEN, if state.is_sharing_screen { GREEN } else { WHITE }, title)
        }
        builtin::DISCORD_CAMERA => (CAMERA, if state.is_camera_on { GREEN } else { WHITE }, String::new()),
        builtin::DISCORD_SOUND => (MUSIC, WHITE, text("soundName")),
        _ if voice.push_to_talk => (RADIO, WHITE, String::new()),
        _ => (WAVES, WHITE, String::new()),
    };

    let has_title = !title.is_empty() || !key.title.is_empty();
    let top = match title.contains('\n') {
        true => 14,
        false if has_title => 24,
        false => 36,
    };
    // Faded while Discord, or this person, is away: the state is then unknown.
    let opacity = if is_ready { 1.0 } else { 0.35 };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 144 144"><g transform="translate(36 {top}) scale(3)" fill="none" stroke="{color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" opacity="{opacity}">{shape}</g></svg>"#
    );
    Display {
        key_id: key.id,
        title,
        image: Some(format!("data:image/svg+xml;base64,{}", BASE64_STANDARD.encode(svg)).into()),
        show_title: true,
        title_alignment: "bottom".into(),
        title_color: WHITE.into(),
    }
}
