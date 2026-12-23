//! Catalogue of the built-in actions. Names and icons live in `src/shared/actions.ts`.

use crate::model::Size;

pub const RUN: &str = "decklet.system.run";
pub const OPEN_URL: &str = "decklet.system.openUrl";
pub const KEYS: &str = "decklet.system.keys";
pub const HTTP: &str = "decklet.system.http";
pub const MONITOR: &str = "decklet.system.monitor";
pub const MIXER: &str = "decklet.audio.mixer";
pub const VOLUME: &str = "decklet.audio.volume";
pub const AUDIO_DEVICE: &str = "decklet.audio.device";
pub const PLAYER: &str = "decklet.media.player";
pub const MEDIA: &str = "decklet.media.control";
pub const MULTI: &str = "decklet.flow.multi";
pub const TIMER: &str = "decklet.time.timer";
/// Not in the catalogue: what a long press on a timer does.
pub const TIMER_RESET: &str = "decklet.time.reset";
pub const PAGE: &str = "decklet.nav.page";
pub const FOLDER: &str = "decklet.nav.folder";
pub const BACK: &str = "decklet.nav.back";
pub const PROFILE: &str = "decklet.nav.profile";
pub const DISCORD_PREFIX: &str = "decklet.discord.";
pub const DISCORD_MUTE: &str = "decklet.discord.mute";
pub const DISCORD_DEAFEN: &str = "decklet.discord.deafen";
pub const DISCORD_CHANNEL: &str = "decklet.discord.channel";
pub const DISCORD_VOLUME: &str = "decklet.discord.volume";
pub const DISCORD_VOICE_MODE: &str = "decklet.discord.voiceMode";
pub const DISCORD_DEVICE: &str = "decklet.discord.device";
pub const DISCORD_PERSON: &str = "decklet.discord.person";
pub const DISCORD_SCREEN: &str = "decklet.discord.screen";
pub const DISCORD_CAMERA: &str = "decklet.discord.camera";
pub const DISCORD_SOUND: &str = "decklet.discord.sound";

/// The two plastics of the keys. Pale for the PC and navigation, dark for voice and plugins.
pub const BONE: &str = "#d9d5c9";
pub const GRAPHITE: &str = "#24282a";

/// Default colours before version 0.4. A key that still has one never had its colour chosen.
pub const OLD_BACKGROUNDS: &[&str] = &[
    "#1e3a5f", "#14532d", "#3f3f46", "#581c87", "#7c2d12", "#713f12", "#27272a", "#134e4a", "#2f3352", "#000000",
];

pub struct ActionDefinition {
    pub id: &'static str,
    pub background: &'static str,
}

const ACTIONS: &[ActionDefinition] = &[
    ActionDefinition { id: RUN, background: BONE },
    ActionDefinition { id: OPEN_URL, background: BONE },
    ActionDefinition { id: KEYS, background: BONE },
    ActionDefinition { id: HTTP, background: BONE },
    ActionDefinition { id: MONITOR, background: BONE },
    ActionDefinition { id: MIXER, background: GRAPHITE },
    ActionDefinition { id: VOLUME, background: GRAPHITE },
    ActionDefinition { id: AUDIO_DEVICE, background: GRAPHITE },
    ActionDefinition { id: PLAYER, background: GRAPHITE },
    ActionDefinition { id: MEDIA, background: GRAPHITE },
    ActionDefinition { id: MULTI, background: BONE },
    ActionDefinition { id: TIMER, background: BONE },
    ActionDefinition { id: PAGE, background: BONE },
    ActionDefinition { id: FOLDER, background: BONE },
    ActionDefinition { id: BACK, background: BONE },
    ActionDefinition { id: PROFILE, background: BONE },
    ActionDefinition { id: DISCORD_MUTE, background: GRAPHITE },
    ActionDefinition { id: DISCORD_DEAFEN, background: GRAPHITE },
    ActionDefinition { id: DISCORD_CHANNEL, background: GRAPHITE },
    ActionDefinition { id: DISCORD_VOLUME, background: GRAPHITE },
    ActionDefinition { id: DISCORD_VOICE_MODE, background: GRAPHITE },
    ActionDefinition { id: DISCORD_DEVICE, background: GRAPHITE },
    ActionDefinition { id: DISCORD_PERSON, background: GRAPHITE },
    ActionDefinition { id: DISCORD_SCREEN, background: GRAPHITE },
    ActionDefinition { id: DISCORD_CAMERA, background: GRAPHITE },
    ActionDefinition { id: DISCORD_SOUND, background: GRAPHITE },
];

/// False for the actions that need a key of their own, and for those of plugins.
pub fn can_be_a_step(id: &str) -> bool {
    find(id).is_some() && ![FOLDER, MIXER, MULTI, TIMER, MONITOR].contains(&id)
}

/// How large a new key is, when there is room.
pub fn preferred_size(id: &str) -> Size {
    match id {
        MIXER => Size { columns: 2, rows: 2 },
        PLAYER => Size { columns: 2, rows: 1 },
        _ => Size::default(),
    }
}

pub fn find(id: &str) -> Option<&'static ActionDefinition> {
    ACTIONS.iter().find(|action| action.id == id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_interface_knows_the_same_actions() {
        let catalogue = include_str!("../../../src/shared/actions.ts");
        for action in super::ACTIONS {
            let line = catalogue.lines().find(|line| line.contains(&format!("{{ id: '{}'", action.id)));
            assert!(line.is_some_and(|line| line.contains(if action.background == super::BONE { "BONE" } else { "GRAPHITE" })), "{}", action.id);
        }
        assert_eq!(catalogue.matches("{ id: '").count(), super::ACTIONS.len());
    }
}
