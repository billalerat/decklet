//! A PC for the tests: nothing here touches the real sound or music. Not compiled in release builds.

use std::sync::{Mutex, PoisonError};

use anyhow::Context as _;

use super::{readings::{Measure, Sharing}, *};

pub struct FakePc(Mutex<Inside>);

struct Inside {
    levels: Levels,
    track: usize,
    turn: usize,
    reads_processor: bool,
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
        Self(Mutex::new(Inside { levels, track: 0, turn: 0, reads_processor: false, is_playing: true }))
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

    fn processor_access(&self) -> Access {
        if self.lock().reads_processor { Access::Ready } else { Access::Off }
    }

    fn set_processor_access(&self, enabled: bool) -> Result<()> {
        self.lock().reads_processor = enabled;
        Ok(())
    }

    fn can_count_images(&self) -> bool {
        self.lock().reads_processor
    }

    fn images(&self) -> FrameRate {
        // The only game of the tests.
        let is_playing = self.programs(false).is_some_and(|(front, _)| front.eq_ignore_ascii_case("jeu.exe"));
        if is_playing { FrameRate { rate: Some(143), low: Some(98) } } else { FrameRate::default() }
    }

    fn chime(&self) {
        log::info!("chime");
    }

    fn sensors(&self) -> Sensors {
        const GIGA: f32 = 1024.0 * 1024.0 * 1024.0;
        let mut sensors = Sensors { cpu_name: "Core i5-14600K".into(), gpu_name: "RTX 5070 Ti".into(), ..Sensors::default() };
        for (id, group, name, label, value, unit) in [
            ("cpu.load", "Processeur", "Charge", "CPU", 34.0, "%"),
            ("cpu.clock", "Processeur", "Fréquence", "CPU", 5300.0, "MHz"),
            ("ram.load", "Mémoire", "Utilisée", "RAM", 57.0, "%"),
            ("ram.used", "Mémoire", "Utilisée (Go)", "RAM", 18.2 * GIGA, "B"),
            ("ram.total", "Mémoire", "Total", "RAM", 31.8 * GIGA, "B"),
            ("gpu.load", "Carte graphique", "Charge", "GPU", 88.0, "%"),
            ("gpu.temp", "Carte graphique", "Température", "GPU", 64.0, "°C"),
            ("gpu.power", "Carte graphique", "Puissance", "GPU", 246.0, "W"),
            ("vram.used", "Carte graphique", "Mémoire utilisée (Go)", "VRAM", 9.4 * GIGA, "B"),
            ("disk.c.load", "Disques", "C: utilisé", "Disque C:", 87.0, "%"),
            ("disk.c.free", "Disques", "C: libre", "Disque C:", 124.0 * GIGA, "B"),
            ("disk.d.load", "Disques", "D: utilisé", "Disque D:", 41.0, "%"),
            ("disk.d.free", "Disques", "D: libre", "Disque D:", 1.1 * 1024.0 * GIGA, "B"),
            ("net.up", "Réseau", "Envoi", "Envoi", 310.0 * 1024.0, "B/s"),
            ("uptime", "PC", "Allumé depuis", "Allumé", 31800.0, "s"),
        ] {
            sensors.add(id, (group, name, label), Some(value), unit);
        }
        if self.lock().reads_processor {
            sensors.add("cpu.temp", ("Processeur", "Température", "CPU"), Some(55.0), "°C");
            sensors.add("cpu.power", ("Processeur", "Puissance", "CPU"), Some(90.0), "W");
        }
        // The only one that moves, for the graphs.
        let turn = &mut self.lock().turn;
        *turn += 1;
        sensors.add("net.down", ("Réseau", "Réception", "Réception"), Some([0.2, 0.6, 3.1, 7.4, 5.0, 1.2, 0.4][*turn % 7] * 1024.0 * 1024.0), "B/s");
        let line = |sensor: &str, label: &str, value, unit: &str| Measure { sensor: sensor.into(), label: label.into(), original: String::new(), value, unit: unit.into() };
        let chip = "CPU [#0]: Intel Core i5-14600K";
        let lines = vec![line(chip, "CPU Package", 57.0, "°C"), line(chip, "CPU Package Power", 92.0, "W"), line("Carte mère", "Ventilateur 1", 980.0, "RPM")];
        // The file named by `DECKLET_FAKE_HWINFO` says whether it shares.
        if std::env::var_os("DECKLET_FAKE_HWINFO").is_none_or(|file| std::path::Path::new(&file).exists()) {
            sensors.add_hwinfo(lines, Sharing::All);
        }
        sensors
    }
}
