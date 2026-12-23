//! What this PC is doing: volumes, music and sensors, shown live on the keys.

#[cfg(debug_assertions)]
mod fake;
#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod hwinfo;
#[cfg(windows)]
mod sensors;
pub mod commands;
pub mod keys;
#[cfg(windows)]
mod frames;
#[cfg(windows)]
pub mod helper;
mod monitor;
mod readings;

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::Result;
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, broadcast::error::RecvError};

use crate::{
    core::Core,
    model::{Event, FrameRate},
    store::ConfigFiles,
};
use readings::{Access, Sensors};

const LEVELS_EVERY: Duration = Duration::from_millis(400);
const PLAYERS_EVERY: Duration = Duration::from_millis(700);
const SENSORS_EVERY: Duration = Duration::from_secs(1);
/// A finger on a slider asks for much more than the eye can follow.
const SHORTEST_PAUSE: Duration = Duration::from_millis(50);
/// Points of the small graphs.
const HISTORY: usize = 40;
/// Players announce the new title before the new cover: it is read again this many times.
const COVER_TRIES: u8 = 6;
const MAX_COVER_BYTES: usize = 2 * 1024 * 1024;

/// A volume that can be set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(tag = "target", rename_all = "camelCase")]
pub enum Target {
    /// The whole PC.
    #[default]
    Master,
    Microphone,
    /// The program in front: the game being played.
    Front,
    /// File name of a program, such as "Discord.exe".
    App { app: String },
    /// Someone in the same voice channel on Discord, by id, or the first one when it is empty.
    /// Not for `Machine`: Discord decides.
    Person { id: String },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    /// From 0 to 1.
    pub volume: f32,
    pub is_muted: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Levels {
    pub master: Option<Level>,
    pub microphone: Option<Level>,
    /// Programs that make sound, by file name in lower case.
    pub apps: HashMap<String, Level>,
    /// File name of the program in front, in lower case.
    pub front: Option<String>,
    /// The devices in use.
    pub output: Choice,
    pub input: Choice,
}

impl Levels {
    pub fn get(&self, target: &Target) -> Option<Level> {
        match target {
            Target::Master => self.master,
            Target::Microphone => self.microphone,
            Target::Front => self.apps.get(self.front.as_ref()?).copied(),
            Target::App { app } => self.apps.get(&app.to_lowercase()).copied(),
            Target::Person { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LevelChange {
    Volume(f32),
    Mute(bool),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    #[default]
    Output,
    Input,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Player {
    /// Identifier of the application for Windows.
    pub app: String,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub cover: Option<Arc<str>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaCommand {
    Toggle,
    Next,
    Previous,
}

/// The PC itself, or a fake one for the tests. Every call may take a moment.
trait Machine: Send + Sync {
    fn levels(&self) -> Result<Levels>;
    fn set_level(&self, target: &Target, change: LevelChange) -> Result<()>;
    fn devices(&self, side: Side) -> Result<Vec<Choice>>;
    fn use_device(&self, id: &str) -> Result<()>;
    /// Programs that make sound, by file name.
    fn sound_apps(&self) -> Result<Vec<Choice>>;
    /// Without covers. The one the user touched last comes first.
    fn players(&self) -> Result<Vec<Player>>;
    fn cover(&self, app: &str) -> Result<Option<Vec<u8>>>;
    fn command(&self, app: &str, command: MediaCommand) -> Result<()>;
    fn sensors(&self) -> Sensors;
    /// Whether the temperature of the processor can be read without another program.
    fn processor_access(&self) -> Access;
    fn set_processor_access(&self, enabled: bool) -> Result<()>;
    fn can_count_images(&self) -> bool;
    /// Those of the program in front.
    fn images(&self) -> FrameRate;
    /// File name of the program in front, and of those that have a window when `with_open` is true.
    /// None while Decklet itself is in front.
    fn programs(&self, with_open: bool) -> Option<(String, Vec<String>)>;
    /// Three notes, for a timer that is over.
    fn chime(&self);
}

pub struct Pc {
    machine: Arc<dyn Machine>,
    state: Mutex<State>,
    /// Something changed: look now instead of waiting.
    look: [Notify; 3],
    /// Sliders being moved. Only the last position matters.
    slides: Mutex<HashMap<Target, f32>>,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    pub levels: Levels,
    pub players: Vec<Player>,
    /// The last ones, for the graphs. The newest is at the end.
    pub sensors: VecDeque<Arc<Sensors>>,
}

const LEVELS: usize = 0;
const PLAYERS: usize = 1;
const SENSORS: usize = 2;

impl Pc {
    pub fn new() -> Self {
        Self { machine: machine(), state: Mutex::default(), look: Default::default(), slides: Mutex::default() }
    }

    pub fn state(&self) -> State {
        self.lock().clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn run<T: Send + 'static>(&self, work: impl FnOnce(&dyn Machine) -> Result<T> + Send + 'static) -> Result<T, String> {
        let machine = Arc::clone(&self.machine);
        let result = tokio::task::spawn_blocking(move || work(&*machine)).await.map_err(|error| error.to_string())?;
        result.map_err(|error| format!("{error:#}"))
    }

    /// Reads the volumes again, for an action that depends on them.
    pub async fn read_level(&self, target: &Target) -> Result<Level, String> {
        let levels = self.run(|machine| machine.levels()).await?;
        let level = levels.get(target);
        self.lock().levels = levels;
        level.ok_or_else(|| match target {
            Target::Master => "Aucune sortie audio.".into(),
            Target::Microphone => "Aucun micro.".into(),
            Target::Front => "L’application au premier plan ne joue pas de son.".into(),
            Target::App { app } => format!("{app} ne joue pas de son en ce moment."),
            Target::Person { .. } => "Cette personne n’est pas dans ton salon vocal.".into(),
        })
    }

    pub async fn set_level(&self, target: &Target, change: LevelChange) -> Result<(), String> {
        let own = target.clone();
        self.run(move |machine| machine.set_level(&own, change)).await?;
        self.look[LEVELS].notify_one();
        Ok(())
    }

    /// Notes where a finger wants a slider. False when this slider is already being moved: the task
    /// that moves it will see the new position, and skip those that came too fast.
    pub fn ask_slide(&self, target: &Target, volume: f32) -> bool {
        self.lock_slides().insert(target.clone(), volume.clamp(0.0, 1.0)).is_none()
    }

    /// The next position to apply. None when the last one was applied: the slider is at rest.
    pub fn next_slide(&self, target: &Target, applied: Option<f32>) -> Option<f32> {
        let mut slides = self.lock_slides();
        let wanted = slides.get(target).copied();
        if wanted == applied {
            slides.remove(target);
            return None;
        }
        wanted
    }

    fn lock_slides(&self) -> MutexGuard<'_, HashMap<Target, f32>> {
        self.slides.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn devices(&self, side: Side) -> Result<Vec<Choice>, String> {
        self.run(move |machine| machine.devices(side)).await
    }

    /// Its id.
    pub async fn current_device(&self, side: Side) -> Result<String, String> {
        let levels = self.run(|machine| machine.levels()).await?;
        Ok(match side {
            Side::Output => levels.output.id,
            Side::Input => levels.input.id,
        })
    }

    pub async fn use_device(&self, id: &str) -> Result<(), String> {
        let id = id.to_owned();
        self.run(move |machine| machine.use_device(&id)).await?;
        self.look[LEVELS].notify_one();
        Ok(())
    }

    pub async fn programs(&self, with_open: bool) -> Option<(String, Vec<String>)> {
        self.run(move |machine| Ok(machine.programs(with_open))).await.ok().flatten()
    }

    pub fn chime(&self) {
        self.machine.chime();
    }

    /// Volumes changed elsewhere, by Discord.
    pub fn look_at_levels(&self) {
        self.look[LEVELS].notify_one();
    }

    pub async fn sound_apps(&self) -> Result<Vec<Choice>, String> {
        self.run(|machine| machine.sound_apps()).await
    }

    pub async fn sensors(&self) -> Result<Sensors, String> {
        let first = self.run(|machine| Ok(machine.sensors())).await?;
        if first.get("cpu.load").is_some() {
            return Ok(first);
        }
        // Loads and speeds need two readings.
        tokio::time::sleep(Duration::from_millis(250)).await;
        self.run(|machine| Ok(machine.sensors())).await
    }

    pub async fn processor_access(&self) -> Result<Access, String> {
        self.run(|machine| Ok(machine.processor_access())).await
    }

    pub async fn can_count_images(&self) -> Result<bool, String> {
        self.run(|machine| Ok(machine.can_count_images())).await
    }

    pub async fn set_processor_access(&self, enabled: bool) -> Result<(), String> {
        self.run(move |machine| machine.set_processor_access(enabled)).await?;
        self.look[SENSORS].notify_one();
        Ok(())
    }

    pub async fn players(&self) -> Result<Vec<Player>, String> {
        self.run(|machine| machine.players()).await
    }

    pub async fn command(&self, app: &str, command: MediaCommand) -> Result<(), String> {
        let app = app.to_owned();
        self.run(move |machine| {
            let players = machine.players()?;
            let player = choose(&players, &app).ok_or_else(|| anyhow::anyhow!("Aucune musique en cours."))?;
            machine.command(&player.app, command)
        })
        .await?;
        self.look[PLAYERS].notify_one();
        Ok(())
    }
}

/// The name of a device without the number Windows gives it: "Haut-parleurs (4- Fosi Audio C3)".
fn without_number(name: &str) -> String {
    match name.split_once(" (").and_then(|(kind, device)| Some((kind, device.split_once("- ")?))) {
        Some((kind, (number, device))) if number.parse::<u32>().is_ok() => format!("{kind} ({device}"),
        _ => name.to_owned(),
    }
}

/// Windows takes a USB device for a new one, with another id and another number, as soon as it changes
/// socket or mode (UAC 1 and UAC 2). Only its name tells that it is the same.
pub fn is_same_device(name: &str, other: &str) -> bool {
    !name.is_empty() && without_number(name) == without_number(other)
}

/// The device a key was set for, even under a new id.
pub fn find_device<'a, T>(devices: &'a [T], read: impl Fn(&T) -> (&str, &str), id: &str, name: &str) -> Option<&'a T> {
    let by_id = devices.iter().find(|device| read(device).0 == id);
    by_id.or_else(|| devices.iter().find(|device| is_same_device(name, read(device).1)))
}

/// The chosen player, or the one Windows puts first.
pub fn choose<'a>(players: &'a [Player], app: &str) -> Option<&'a Player> {
    if app.is_empty() { players.first() } else { players.iter().find(|player| player.app == app) }
}

fn machine() -> Arc<dyn Machine> {
    #[cfg(debug_assertions)]
    if std::env::var_os("DECKLET_FAKE_PC").is_some() || cfg!(test) {
        return Arc::new(fake::FakePc::default());
    }
    #[cfg(windows)]
    return Arc::new(WindowsPc::default());
    #[cfg(not(windows))]
    return Arc::new(NoPc);
}

#[cfg(windows)]
#[derive(Default)]
struct WindowsPc {
    sensors: sensors::Reader,
}

#[cfg(windows)]
impl Machine for WindowsPc {
    fn levels(&self) -> Result<Levels> {
        audio::levels()
    }

    fn set_level(&self, target: &Target, change: LevelChange) -> Result<()> {
        audio::set_level(target, change)
    }

    fn devices(&self, side: Side) -> Result<Vec<Choice>> {
        audio::devices(side)
    }

    fn use_device(&self, id: &str) -> Result<()> {
        audio::use_device(id)
    }

    fn sound_apps(&self) -> Result<Vec<Choice>> {
        audio::sound_apps()
    }

    fn players(&self) -> Result<Vec<Player>> {
        media::players()
    }

    fn cover(&self, app: &str) -> Result<Option<Vec<u8>>> {
        media::cover(app)
    }

    fn command(&self, app: &str, command: MediaCommand) -> Result<()> {
        media::command(app, command)
    }

    fn sensors(&self) -> Sensors {
        self.sensors.read()
    }

    fn processor_access(&self) -> Access {
        helper::access()
    }

    fn set_processor_access(&self, enabled: bool) -> Result<()> {
        helper::change(enabled).map_err(anyhow::Error::msg)
    }

    fn can_count_images(&self) -> bool {
        helper::can_count_images()
    }

    fn images(&self) -> FrameRate {
        let whole = |value: f32| value.round() as u16;
        // Asked even without a game: the count must be ready when it comes.
        let rate = helper::read_images(crate::windows_list::front_process().unwrap_or(0));
        rate.map_or_else(FrameRate::default, |rate| FrameRate { rate: Some(whole(rate.per_second)), low: rate.low.map(whole) })
    }

    fn programs(&self, with_open: bool) -> Option<(String, Vec<String>)> {
        crate::windows_list::programs(with_open)
    }

    fn chime(&self) {
        audio::chime();
    }
}

#[cfg(not(windows))]
struct NoPc;

#[cfg(not(windows))]
impl Machine for NoPc {
    fn levels(&self) -> Result<Levels> {
        Ok(Levels::default())
    }
    fn set_level(&self, _: &Target, _: LevelChange) -> Result<()> {
        anyhow::bail!("Disponible sous Windows seulement.")
    }
    fn devices(&self, _: Side) -> Result<Vec<Choice>> {
        Ok(Vec::new())
    }
    fn use_device(&self, _: &str) -> Result<()> {
        anyhow::bail!("Disponible sous Windows seulement.")
    }
    fn sound_apps(&self) -> Result<Vec<Choice>> {
        Ok(Vec::new())
    }
    fn players(&self) -> Result<Vec<Player>> {
        Ok(Vec::new())
    }
    fn cover(&self, _: &str) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn command(&self, _: &str, _: MediaCommand) -> Result<()> {
        anyhow::bail!("Disponible sous Windows seulement.")
    }
    fn sensors(&self) -> Sensors {
        Sensors::default()
    }
    fn processor_access(&self) -> Access {
        Access::Unsupported
    }
    fn set_processor_access(&self, _: bool) -> Result<()> {
        anyhow::bail!("Disponible sous Windows seulement.")
    }
    fn can_count_images(&self) -> bool {
        false
    }
    fn images(&self) -> FrameRate {
        FrameRate::default()
    }
    fn programs(&self, _: bool) -> Option<(String, Vec<String>)> {
        None
    }
    fn chime(&self) {}
}

/// Watches the PC, but only what the keys of the current profile show.
pub fn start(core: &Arc<Core>) {
    let own = Arc::clone(core);
    let mut events = core.subscribe();
    tokio::spawn(async move {
        loop {
            match events.recv().await {
                // Keys may have come or changed.
                Ok(Event::State { .. }) | Err(RecvError::Lagged(_)) => own.pc().look.iter().for_each(Notify::notify_one),
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
    tokio::spawn(watch(Arc::clone(core), LEVELS, LEVELS_EVERY));
    tokio::spawn(watch(Arc::clone(core), PLAYERS, PLAYERS_EVERY));
    tokio::spawn(watch(Arc::clone(core), SENSORS, SENSORS_EVERY));
    tokio::spawn(watch_images(Arc::clone(core)));
}

/// The images per second, under the clock of the deck.
async fn watch_images(core: Arc<Core>) {
    let mut timer = tokio::time::interval(SENSORS_EVERY);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        timer.tick().await;
        let shown = if core.shows_frames() {
            core.pc().run(|machine| Ok(machine.can_count_images().then(|| machine.images()))).await.unwrap_or_default()
        } else {
            None
        };
        core.show_frames(shown);
    }
}

async fn watch(core: Arc<Core>, what: usize, every: Duration) {
    let is_shown = |key: &crate::model::Key| match what {
        LEVELS => keys::needs_levels(&key.action_id),
        PLAYERS => keys::needs_players(&key.action_id),
        _ => keys::needs_sensors(&key.action_id),
    };
    let mut covers = Covers::default();
    let mut last_error = String::new();
    loop {
        let pc = core.pc();
        if core.shows(is_shown) {
            let result = match what {
                LEVELS => pc.run(|machine| machine.levels()).await.map(|levels| pc.lock().levels = levels),
                PLAYERS => covers.read_players(pc).await.map(|players| pc.lock().players = players),
                _ => pc.run(|machine| Ok(machine.sensors())).await.map(|sensors| {
                    let mut state = pc.lock();
                    state.sensors.push_back(Arc::new(sensors));
                    let extra = state.sensors.len().saturating_sub(HISTORY);
                    state.sensors.drain(..extra);
                }),
            };
            // Said once, not at every turn.
            match result {
                Ok(()) => last_error.clear(),
                Err(error) if error != last_error => {
                    log::warn!("this PC does not answer: {error}");
                    last_error = error;
                }
                Err(_) => {}
            }
            let (state, discord) = (pc.state(), core.discord().state());
            core.show(core.keys(is_shown).iter().map(|key| keys::display(key, &state, &discord)).collect());
            tokio::time::sleep(SHORTEST_PAUSE).await;
            let _ = tokio::time::timeout(every, pc.look[what].notified()).await;
        } else {
            pc.look[what].notified().await;
        }
    }
}

/// Covers already read, by player.
#[derive(Default)]
struct Covers(HashMap<String, Cover>);

#[derive(Default)]
struct Cover {
    track: (String, String),
    image: Option<Arc<str>>,
    tries: u8,
}

impl Covers {
    async fn read_players(&mut self, pc: &Pc) -> Result<Vec<Player>, String> {
        let mut players = pc.run(|machine| machine.players()).await?;
        self.0.retain(|app, _| players.iter().any(|player| player.app == *app));
        for player in &mut players {
            let cover = self.0.entry(player.app.clone()).or_default();
            let track = (player.title.clone(), player.artist.clone());
            if cover.track != track {
                *cover = Cover { track, image: cover.image.take(), tries: COVER_TRIES };
            }
            if cover.tries > 0 {
                cover.tries -= 1;
                let app = player.app.clone();
                let data = pc.run(move |machine| machine.cover(&app)).await.unwrap_or_default();
                cover.image = data.and_then(|data| data_url(&data));
            }
            player.cover.clone_from(&cover.image);
        }
        Ok(players)
    }
}

fn data_url(data: &[u8]) -> Option<Arc<str>> {
    let mime = crate::model::image_mime(ConfigFiles::image_type(data)?)?;
    (data.len() <= MAX_COVER_BYTES).then(|| format!("data:{mime};base64,{}", BASE64_STANDARD.encode(data)).into())
}

#[cfg(test)]
mod tests;
