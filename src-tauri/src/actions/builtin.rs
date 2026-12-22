//! Catalogue of the built-in actions. Names and icons live in `src/shared/actions.ts`.

pub const RUN: &str = "decklet.system.run";
pub const OPEN_URL: &str = "decklet.system.openUrl";
pub const KEYS: &str = "decklet.system.keys";
pub const HTTP: &str = "decklet.system.http";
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

pub struct ActionDefinition {
    pub id: &'static str,
    pub background: &'static str,
}

const ACTIONS: &[ActionDefinition] = &[
    ActionDefinition { id: RUN, background: "#1e3a5f" },
    ActionDefinition { id: OPEN_URL, background: "#14532d" },
    ActionDefinition { id: KEYS, background: "#3f3f46" },
    ActionDefinition { id: HTTP, background: "#581c87" },
    ActionDefinition { id: PAGE, background: "#7c2d12" },
    ActionDefinition { id: FOLDER, background: "#713f12" },
    ActionDefinition { id: BACK, background: "#27272a" },
    ActionDefinition { id: PROFILE, background: "#134e4a" },
    ActionDefinition { id: DISCORD_MUTE, background: "#2f3352" },
    ActionDefinition { id: DISCORD_DEAFEN, background: "#2f3352" },
    ActionDefinition { id: DISCORD_CHANNEL, background: "#2f3352" },
    ActionDefinition { id: DISCORD_VOLUME, background: "#2f3352" },
    ActionDefinition { id: DISCORD_VOICE_MODE, background: "#2f3352" },
    ActionDefinition { id: DISCORD_DEVICE, background: "#2f3352" },
    ActionDefinition { id: DISCORD_PERSON, background: "#2f3352" },
    ActionDefinition { id: DISCORD_SCREEN, background: "#2f3352" },
    ActionDefinition { id: DISCORD_CAMERA, background: "#2f3352" },
    ActionDefinition { id: DISCORD_SOUND, background: "#2f3352" },
];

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
            assert!(line.is_some_and(|line| line.contains(action.background)), "{}", action.id);
        }
        assert_eq!(catalogue.matches("{ id: '").count(), super::ACTIONS.len());
    }
}
