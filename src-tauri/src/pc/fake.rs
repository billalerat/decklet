//! A PC for the tests: nothing here touches the real sound or music. Not compiled in release builds.

use std::sync::{Mutex, PoisonError};

use anyhow::Context as _;

use super::*;

pub struct FakePc(Mutex<Inside>);

struct Inside {
    levels: Levels,
    track: usize,
    is_playing: bool,
}

const TRACKS: [(&str, &str); 2] = [("Premier titre", "Une artiste"), ("Un deuxième titre bien plus long", "Un groupe")];

impl Default for FakePc {
    fn default() -> Self {
        let level = |volume| Level { volume, is_muted: false };
        let apps = [("discord.exe", 0.5), ("jeu.exe", 0.8)].map(|(app, volume)| (app.to_owned(), level(volume))).into();
        let levels = Levels {
            master: Some(level(0.72)),
            microphone: Some(level(0.9)),
            apps,
            front: Some("jeu.exe".into()),
            output: choices(Side::Output).remove(0),
            input: choices(Side::Input).remove(0),
        };
        Self(Mutex::new(Inside { levels, track: 0, is_playing: true }))
    }
}

fn choices(side: Side) -> Vec<Choice> {
    let list: &[(&str, &str)] = match side {
        Side::Output => &[("speakers", "Haut-parleurs (4- Petit ampli)"), ("headset", "Casque (Sans fil)")],
        Side::Input => &[("mic", "Micro (Studio)")],
    };
    list.iter().map(|(id, name)| Choice { id: (*id).into(), name: (*name).into() }).collect()
}

impl FakePc {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Machine for FakePc {
    fn levels(&self) -> Result<Levels> {
        Ok(self.lock().levels.clone())
    }

    fn set_level(&self, target: &Target, change: LevelChange) -> Result<()> {
        let levels = &mut self.lock().levels;
        let level = match target {
            Target::Master => levels.master.as_mut(),
            Target::Microphone => levels.microphone.as_mut(),
            Target::Front => levels.front.clone().and_then(|app| levels.apps.get_mut(&app)),
            Target::App { app } => levels.apps.get_mut(&app.to_lowercase()),
            Target::Person { .. } => None,
        };
        let level = level.ok_or_else(|| anyhow::anyhow!("silence"))?;
        match change {
            LevelChange::Volume(volume) => level.volume = volume,
            LevelChange::Mute(is_muted) => level.is_muted = is_muted,
        }
        Ok(())
    }

    fn devices(&self, side: Side) -> Result<Vec<Choice>> {
        Ok(choices(side))
    }

    fn use_device(&self, id: &str) -> Result<()> {
        self.lock().levels.output = choices(Side::Output).into_iter().find(|device| device.id == id).context("Ce périphérique audio n’est pas branché.")?;
        Ok(())
    }

    fn sound_apps(&self) -> Result<Vec<Choice>> {
        Ok([("Discord.exe", "Discord"), ("Jeu.exe", "Un jeu")].map(|(id, name)| Choice { id: id.into(), name: name.into() }).into())
    }

    fn players(&self) -> Result<Vec<Player>> {
        let inside = self.lock();
        let (title, artist) = TRACKS[inside.track];
        Ok(vec![Player { app: "Music".into(), title: title.into(), artist: artist.into(), is_playing: inside.is_playing, cover: None }])
    }

    fn cover(&self, _: &str) -> Result<Option<Vec<u8>>> {
        let color = ["#e2596b", "#1f7a8c"][self.lock().track];
        let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="300"><rect width="300" height="300" fill="{color}"/><circle cx="190" cy="110" r="70" fill="#f3b562"/></svg>"##);
        Ok(Some(svg.into_bytes()))
    }

    fn command(&self, _: &str, command: MediaCommand) -> Result<()> {
        let mut inside = self.lock();
        match command {
            MediaCommand::Toggle => inside.is_playing = !inside.is_playing,
            MediaCommand::Next | MediaCommand::Previous => inside.track = 1 - inside.track,
        }
        Ok(())
    }

    /// The file named by `DECKLET_FAKE_PROGRAMS`: the program in front, then the open ones.
    fn programs(&self, _: bool) -> Option<(String, Vec<String>)> {
        let text = std::fs::read_to_string(std::env::var_os("DECKLET_FAKE_PROGRAMS")?).ok()?;
        let mut lines = text.lines().map(str::to_owned);
        Some((lines.next()?, lines.collect()))
    }

    fn chime(&self) {
        log::info!("chime");
    }

    fn sensors(&self) -> Sensors {
        Sensors { cpu: Some(34.0), memory: Some(57.0), gpu: Some(88.0), gpu_temperature: Some(64.0) }
    }
}
