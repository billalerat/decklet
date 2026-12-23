//! What the keys for sound, music and sensors show, and what happens when they are pressed.

use serde::Deserialize;
use serde_json::json;

use super::{Level, LevelChange, MediaCommand, Pc, Side, State, Target, choose, find_device, is_same_device};
use crate::{
    actions::{ActionResult, builtin},
    core::Core,
    discord::{DiscordState, Person},
    model::{ActionSettings, Channel, Display, Gauge, Key, KeyButton, Light, Widget},
};

pub fn needs_levels(action: &str) -> bool {
    matches!(action, builtin::MIXER | builtin::VOLUME | builtin::AUDIO_DEVICE)
}

pub fn needs_players(action: &str) -> bool {
    matches!(action, builtin::PLAYER | builtin::MEDIA)
}

pub fn needs_sensors(action: &str) -> bool {
    action == builtin::MONITOR
}

/// Missing or unknown settings count as the default ones: a key is always drawn.
fn read<T: Default + for<'a> Deserialize<'a>>(settings: &ActionSettings) -> T {
    serde_json::from_value(settings.clone().into()).unwrap_or_default()
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct MixerSettings {
    channels: Vec<ChannelSettings>,
}

#[derive(Default, Deserialize)]
pub struct ChannelSettings {
    #[serde(flatten)]
    target: Target,
    #[serde(default)]
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum VolumeChange {
    #[default]
    Up,
    Down,
    Set,
    Mute,
}

#[derive(Deserialize)]
#[serde(default)]
pub struct VolumeSettings {
    #[serde(flatten)]
    target: Target,
    name: String,
    change: VolumeChange,
    amount: f32,
}

impl Default for VolumeSettings {
    fn default() -> Self {
        Self { target: Target::Master, name: String::new(), change: VolumeChange::Up, amount: 5.0 }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DeviceSettings {
    side: Side,
    device_id: String,
    device_name: String,
    /// The key goes back and forth between both when there is a second one.
    other_id: String,
    other_name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PlayerSettings {
    /// Empty: the one being used.
    app: String,
}

#[derive(Deserialize)]
#[serde(default)]
pub struct MediaSettings {
    app: String,
    command: MediaCommand,
}

impl Default for MediaSettings {
    fn default() -> Self {
        Self { app: String::new(), command: MediaCommand::Toggle }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Sensor {
    #[default]
    All,
    Cpu,
    Gpu,
    Memory,
    GpuTemperature,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct MonitorSettings {
    sensor: Sensor,
}

pub fn display(key: &Key, state: &State, discord: &DiscordState) -> Display {
    let shown = match key.action_id.as_str() {
        builtin::MIXER => Display { widget: Some(mixer(&read(&key.settings), state, discord)), ..Display::default() },
        builtin::VOLUME => volume(&read(&key.settings), state),
        builtin::AUDIO_DEVICE => device(&read(&key.settings), state),
        builtin::PLAYER => player(&read(&key.settings), state),
        builtin::MEDIA => media(&read(&key.settings), state),
        _ => monitor(&read(&key.settings), state),
    };
    Display { key_id: key.id, ..shown }
}

fn percent(volume: f32) -> String {
    format!("{:.0} %", volume * 100.0)
}

fn default_name(target: &Target) -> String {
    match target {
        Target::Master => "PC".into(),
        Target::Microphone => "Micro".into(),
        Target::Front => "Jeu".into(),
        Target::App { app } => app.strip_suffix(".exe").unwrap_or(app).to_owned(),
        Target::Person { .. } => "Ami".into(),
    }
}

fn name_of(name: &str, target: &Target) -> String {
    if name.is_empty() { default_name(target) } else { name.to_owned() }
}

/// Discord goes up to 200 %: the middle of the slider is the normal volume.
const MAX_PERSON: f32 = 200.0;

fn find_person<'a>(discord: &'a DiscordState, id: &str) -> Option<&'a Person> {
    discord.people.iter().find(|person| id.is_empty() || person.id == id)
}

fn person_level(discord: &DiscordState, id: &str) -> Option<Level> {
    let person = find_person(discord, id)?;
    Some(Level { volume: (person.volume as f32 / MAX_PERSON).clamp(0.0, 1.0), is_muted: person.mute })
}

fn mixer(settings: &MixerSettings, state: &State, discord: &DiscordState) -> Widget {
    let channel = |channel: &ChannelSettings| {
        let (level, full) = match &channel.target {
            Target::Person { id } => (person_level(discord, id), MAX_PERSON),
            target => (state.levels.get(target), 100.0),
        };
        let friend = match &channel.target {
            Target::Person { id } if channel.name.is_empty() => find_person(discord, id),
            _ => None,
        };
        Channel {
            name: friend.map_or_else(|| name_of(&channel.name, &channel.target), |person| person.name.clone()),
            volume: level.map_or(0.0, |level| (level.volume * 1000.0).round() / 1000.0),
            percent: level.map_or(0, |level| (level.volume * full).round() as u16),
            is_muted: level.is_some_and(|level| level.is_muted),
            is_available: level.is_some(),
        }
    };
    Widget::Mixer { channels: settings.channels.iter().map(channel).collect() }
}

fn volume(settings: &VolumeSettings, state: &State) -> Display {
    let level = state.levels.get(&settings.target);
    let is_muted = level.is_some_and(|level| level.is_muted);
    let symbol = match (&settings.target, is_muted, &settings.change) {
        (Target::Microphone, true, _) => "mic-off",
        (Target::Microphone, ..) => "mic",
        (_, true, _) => "volume-x",
        (.., VolumeChange::Down) => "volume-1",
        _ => "volume-2",
    };
    Display {
        symbol: Some(symbol),
        light: if is_muted { Light::Alert } else { Light::Off },
        title: name_of(&settings.name, &settings.target),
        status: match level {
            None => "Aucun son".into(),
            Some(_) if is_muted => "Coupé".into(),
            Some(level) => percent(level.volume),
        },
        is_dimmed: level.is_none(),
        ..Display::default()
    }
}

/// "Haut-parleurs (2- Fosi Audio C3)" says more inside the brackets, "XG27AQDMGR (NVIDIA…)" before them.
pub fn short_device_name(name: &str) -> &str {
    const VAGUE: &[&str] = &["haut-parleur", "speaker", "casque", "headphone", "headset", "écouteur", "micro", "réseau de micro", "line", "digital"];
    let Some((kind, device)) = name.split_once(" (").and_then(|(kind, rest)| Some((kind, rest.strip_suffix(')')?))) else { return name };
    if !VAGUE.iter().any(|vague| kind.to_lowercase().starts_with(vague)) {
        return kind;
    }
    // Windows numbers the devices plugged into several sockets.
    match device.split_once("- ") {
        Some((number, rest)) if number.chars().all(|letter| letter.is_ascii_digit()) => rest,
        _ => device,
    }
}

fn device(settings: &DeviceSettings, state: &State) -> Display {
    let current = match settings.side {
        Side::Output => &state.levels.output,
        Side::Input => &state.levels.input,
    };
    let is_exact = [&settings.device_id, &settings.other_id].contains(&&current.id);
    let is_used = |id: &str, name: &str| !id.is_empty() && (current.id == id || !is_exact && is_same_device(name, &current.name));
    let is_first = is_used(&settings.device_id, &settings.device_name);
    let is_other = !is_first && is_used(&settings.other_id, &settings.other_name);
    let name = if is_other { &settings.other_name } else { &settings.device_name };
    let has_two = !settings.other_id.is_empty();
    Display {
        symbol: Some(if settings.side == Side::Input { "mic" } else if is_other { "headphones" } else { "speaker" }),
        // With two devices, one of them is nearly always in use: the lamp would say nothing.
        light: if is_first && !has_two { Light::On } else { Light::Off },
        title: short_device_name(name).to_owned(),
        status: if is_first || is_other { "Utilisé".into() } else { String::new() },
        ..Display::default()
    }
}

fn player(settings: &PlayerSettings, state: &State) -> Display {
    let player = choose(&state.players, &settings.app);
    Display {
        widget: Some(Widget::Player {
            title: player.map(|player| player.title.clone()).unwrap_or_default(),
            artist: player.map(|player| player.artist.clone()).unwrap_or_default(),
            cover: player.and_then(|player| player.cover.clone()),
            is_playing: player.is_some_and(|player| player.is_playing),
            is_available: player.is_some(),
        }),
        ..Display::default()
    }
}

fn media(settings: &MediaSettings, state: &State) -> Display {
    let player = choose(&state.players, &settings.app);
    let is_playing = player.is_some_and(|player| player.is_playing);
    let (symbol, title) = match settings.command {
        MediaCommand::Toggle if is_playing => ("pause", "Pause"),
        MediaCommand::Toggle => ("play", "Lecture"),
        MediaCommand::Next => ("skip-forward", "Suivant"),
        MediaCommand::Previous => ("skip-back", "Précédent"),
    };
    Display {
        symbol: Some(symbol),
        light: if is_playing && settings.command == MediaCommand::Toggle { Light::On } else { Light::Off },
        title: title.into(),
        is_dimmed: player.is_none(),
        ..Display::default()
    }
}

fn monitor(settings: &MonitorSettings, state: &State) -> Display {
    let last = state.sensors.back().copied().unwrap_or_default();
    let gauge = |name: &str, value: Option<f32>, unit: &str| Gauge {
        name: name.into(),
        value: value.map(f32::round),
        text: value.map_or_else(|| "–".into(), |value| format!("{value:.0}{unit}")),
    };
    let gauges = match settings.sensor {
        Sensor::All => vec![
            gauge("CPU", last.cpu, " %"),
            gauge("GPU", last.gpu, " %"),
            gauge("RAM", last.memory, " %"),
            gauge("Temp", last.gpu_temperature, "°"),
        ],
        Sensor::Cpu => vec![gauge("Processeur", last.cpu, " %")],
        Sensor::Gpu => vec![gauge("Carte graphique", last.gpu, " %")],
        Sensor::Memory => vec![gauge("Mémoire", last.memory, " %")],
        Sensor::GpuTemperature => vec![gauge("Carte graphique", last.gpu_temperature, "°")],
    };
    let history = state.sensors.iter().filter_map(|sensors| match settings.sensor {
        Sensor::All => None,
        Sensor::Cpu => sensors.cpu,
        Sensor::Gpu => sensors.gpu,
        Sensor::Memory => sensors.memory,
        Sensor::GpuTemperature => sensors.gpu_temperature,
    });
    Display { widget: Some(Widget::Monitor { gauges, history: history.map(|value| value.round() as u8).collect() }), ..Display::default() }
}

pub async fn change_volume(pc: &Pc, settings: VolumeSettings) -> ActionResult {
    let level = pc.read_level(&settings.target).await?;
    let step = settings.amount.clamp(0.0, 100.0) / 100.0;
    let change = match settings.change {
        VolumeChange::Up => LevelChange::Volume((level.volume + step).min(1.0)),
        VolumeChange::Down => LevelChange::Volume((level.volume - step).max(0.0)),
        VolumeChange::Set => LevelChange::Volume(step),
        VolumeChange::Mute => LevelChange::Mute(!level.is_muted),
    };
    pc.set_level(&settings.target, change).await?;
    let name = name_of(&settings.name, &settings.target);
    Ok(match change {
        LevelChange::Volume(volume) => format!("{name} : {}.", percent(volume)),
        LevelChange::Mute(true) => format!("{name} : son coupé."),
        LevelChange::Mute(false) => format!("{name} : son remis."),
    })
}

pub async fn change_device(pc: &Pc, settings: DeviceSettings) -> ActionResult {
    if settings.device_id.is_empty() {
        return Err("Choisis un périphérique audio.".into());
    }
    let (devices, current) = (pc.devices(settings.side).await?, pc.current_device(settings.side).await?);
    let find = |id: &str, name: &str| find_device(&devices, |device| (&device.id, &device.name), id, name);
    let first = find(&settings.device_id, &settings.device_name);
    let has_two = !settings.other_id.is_empty();
    let other = if has_two { find(&settings.other_id, &settings.other_name) } else { None };

    let next = [first, other].into_iter().flatten().find(|device| device.id != current);
    let missing = if first.is_none() { Some(&settings.device_name) } else { other.is_none().then_some(&settings.other_name).filter(|_| has_two) };
    let device = match (next, missing) {
        (Some(device), _) => device,
        (None, Some(name)) => return Err(format!("{} n’est pas branché.", short_device_name(name))),
        (None, None) => first.ok_or("Ce périphérique n’est pas branché.")?,
    };
    pc.use_device(&device.id).await?;
    Ok(format!("{} est utilisé.", short_device_name(&device.name)))
}

pub async fn control_player(pc: &Pc, settings: PlayerSettings) -> ActionResult {
    pc.command(&settings.app, MediaCommand::Toggle).await?;
    Ok(String::new())
}

pub async fn control_media(pc: &Pc, settings: MediaSettings) -> ActionResult {
    pc.command(&settings.app, settings.command).await?;
    Ok(String::new())
}

async fn set_level(core: &Core, target: &Target, change: LevelChange) -> Result<(), String> {
    let Target::Person { id } = target else { return core.pc().set_level(target, change).await };
    let settings = match change {
        LevelChange::Volume(volume) => json!({ "volume": (volume * MAX_PERSON).round() as u32 }),
        LevelChange::Mute(is_muted) => json!({ "mute": is_muted }),
    };
    let person = find_person(&core.discord().state(), id).ok_or("Cette personne n’est pas dans ton salon vocal.")?.id.clone();
    core.discord().set_person(&person, settings).await?;
    core.pc().look_at_levels();
    Ok(())
}

/// A finger moves a slider of a key.
pub async fn slide(core: &Core, key: &Key, index: usize, value: f32) {
    if key.action_id == builtin::MIXER
        && let Some(channel) = read::<MixerSettings>(&key.settings).channels.into_iter().nth(index)
    {
        let target = channel.target;
        if !core.pc().ask_slide(&target, value) {
            return;
        }
        let mut applied = None;
        while let Some(volume) = core.pc().next_slide(&target, applied) {
            if let Err(error) = set_level(core, &target, LevelChange::Volume(volume)).await {
                log::warn!("volume not set: {error}");
            }
            applied = Some(volume);
        }
    }
}

/// A finger presses a button drawn inside a key.
pub async fn press_button(core: &Core, key: &Key, button: KeyButton) -> Result<(), String> {
    let pc = core.pc();
    match (key.action_id.as_str(), button) {
        (builtin::MIXER, KeyButton::Mute { index }) => {
            let settings: MixerSettings = read(&key.settings);
            let Some(channel) = settings.channels.into_iter().nth(index.into()) else { return Ok(()) };
            let level = match &channel.target {
                Target::Person { id } => person_level(&core.discord().state(), id).ok_or("Cette personne n’est pas dans ton salon vocal.")?,
                target => pc.read_level(target).await?,
            };
            set_level(core, &channel.target, LevelChange::Mute(!level.is_muted)).await
        }
        (builtin::PLAYER, KeyButton::Media { command }) => {
            let settings: PlayerSettings = read(&key.settings);
            pc.command(&settings.app, command).await
        }
        _ => Ok(()),
    }
}

