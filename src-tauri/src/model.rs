//! Everything persisted on disk or exchanged with the windows. `src/shared/model.ts` mirrors it.

use std::{collections::BTreeMap, fmt, path::PathBuf, str::FromStr, sync::Arc};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use uuid::Uuid;

use crate::{discord::DiscordState, pc::MediaCommand};

pub const MAX_COLUMNS: u8 = 12;
pub const MAX_ROWS: u8 = 8;
const MAX_NAME: usize = 60;
const MAX_TITLE: usize = 120;

pub type ActionSettings = serde_json::Map<String, serde_json::Value>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grid {
    pub columns: u8,
    pub rows: u8,
}

impl Grid {
    pub fn is_valid(self) -> bool {
        (1..=MAX_COLUMNS).contains(&self.columns) && (1..=MAX_ROWS).contains(&self.rows)
    }

    pub fn contains(self, position: Position) -> bool {
        position.column < self.columns && position.row < self.rows
    }
}

/// How many cells a key covers, from its position to the right and down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub columns: u8,
    pub rows: u8,
}

impl Default for Size {
    fn default() -> Self {
        Self { columns: 1, rows: 1 }
    }
}

impl Size {
    pub fn is_valid(self) -> bool {
        (1..=MAX_COLUMNS).contains(&self.columns) && (1..=MAX_ROWS).contains(&self.rows)
    }

    fn is_one_cell(&self) -> bool {
        *self == Self::default()
    }
}

/// Zero-based, written "column,row". Same coordinates as the Stream Deck SDK.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub column: u8,
    pub row: u8,
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{}", self.column, self.row)
    }
}

impl FromStr for Position {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        const ERROR: &str = "position must look like \"column,row\"";
        let (column, row) = text.split_once(',').ok_or(ERROR)?;
        Ok(Self {
            column: column.parse().map_err(|_| ERROR)?,
            row: row.parse().map_err(|_| ERROR)?,
        })
    }
}

impl Serialize for Position {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Position {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(D::Error::custom)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Icon {
    #[default]
    Default,
    Emoji {
        value: String,
    },
    /// Name of a file in the `images/` folder.
    Image {
        file: String,
        #[serde(default)]
        style: ImageStyle,
    },
}

/// How a picture is put on a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImageStyle {
    /// Fills the key.
    #[default]
    Tile,
    /// Laid on the key, whose colour shows around it.
    Cutout,
    /// One colour, replaced by the one the text of the key has.
    Ink,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    /// Stable for the life of the key, even when moved: becomes the SDK `context` for plugins.
    pub id: Uuid,
    pub action_id: String,
    pub title: String,
    pub icon: Icon,
    pub background: String,
    #[serde(default, skip_serializing_if = "Size::is_one_cell")]
    pub size: Size,
    pub settings: ActionSettings,
    /// Current state of a plugin action that has several (on / off).
    #[serde(default)]
    pub state: usize,
    /// Done by a second press right after the first, and by a press that lasts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double: Option<KeyAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long: Option<KeyAction>,
    /// Shown on every page where its place is free.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Files a plugin attached to the key (`setResources`).
    #[serde(default, skip_serializing_if = "ActionSettings::is_empty")]
    pub resources: ActionSettings,
}

/// An action without a key of its own: another gesture, or a step of several.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyAction {
    pub action_id: String,
    #[serde(default)]
    pub settings: ActionSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Gesture {
    Double,
    Long,
}

/// A program that brings up a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRule {
    /// File name, such as "RainbowSix.exe".
    pub app: String,
    pub name: String,
    /// True as long as it is open, false only while it is in front.
    #[serde(default)]
    pub while_open: bool,
    /// The page to show with it. None: the last one seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub id: Uuid,
    pub name: String,
    /// Set for folders: the page that holds the folder key.
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    /// Shown on the deck in place of the number of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Icon>,
    /// For a folder: closes by itself this many seconds after a press.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_back: Option<u8>,
    pub keys: BTreeMap<Position, Key>,
}

impl Key {
    /// True when both keys, at these positions, would share a cell.
    pub fn overlaps(&self, at: Position, other: &Key, other_at: Position) -> bool {
        let meets = |start: u8, length: u8, other: u8, other_length: u8| {
            u16::from(start) < u16::from(other) + u16::from(other_length)
                && u16::from(other) < u16::from(start) + u16::from(length)
        };
        meets(at.column, self.size.columns, other_at.column, other.size.columns)
            && meets(at.row, self.size.rows, other_at.row, other.size.rows)
    }

    /// False when a part of the key would leave the grid.
    pub fn fits(&self, at: Position, grid: Grid) -> bool {
        u16::from(at.column) + u16::from(self.size.columns) <= u16::from(grid.columns)
            && u16::from(at.row) + u16::from(self.size.rows) <= u16::from(grid.rows)
    }
}

impl Page {
    pub fn new(name: String, parent_id: Option<Uuid>) -> Self {
        Self { id: Uuid::new_v4(), name, parent_id, icon: None, auto_back: None, keys: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub version: u32,
    pub id: Uuid,
    pub name: String,
    pub grid: Grid,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<AppRule>,
    pub pages: Vec<Page>,
}

impl Profile {
    /// Where the key shown at a position really is: on this page, or pinned on another one.
    pub fn locate(&self, page_id: Uuid, position: Position) -> Option<Uuid> {
        self.visible_keys(page_id).into_iter().find(|(_, at, _)| *at == position).map(|(home, ..)| home)
    }

    /// The keys a page shows, with the page they belong to. Its own come first, then the pinned ones
    /// of the other pages, in order, as long as their place is free. `layout` in `model.ts` does the same.
    pub fn visible_keys(&self, page_id: Uuid) -> Vec<(Uuid, Position, &Key)> {
        let Some(page) = self.page(page_id) else { return Vec::new() };
        let mut shown: Vec<_> = page.keys.iter().map(|(position, key)| (page_id, *position, key)).collect();
        for other in self.pages.iter().filter(|other| other.id != page_id) {
            for (position, key) in other.keys.iter().filter(|(_, key)| key.pinned) {
                if !shown.iter().any(|(_, at, shown)| key.overlaps(*position, shown, *at)) {
                    shown.push((other.id, *position, key));
                }
            }
        }
        shown
    }

    pub fn page(&self, id: Uuid) -> Option<&Page> {
        self.pages.iter().find(|page| page.id == id)
    }

    pub fn page_mut(&mut self, id: Uuid) -> Option<&mut Page> {
        self.pages.iter_mut().find(|page| page.id == id)
    }

    pub fn root_pages(&self) -> impl Iterator<Item = &Page> {
        self.pages.iter().filter(|page| page.parent_id.is_none())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub version: u32,
    pub profile_order: Vec<Uuid>,
    pub active_profile_id: Option<Uuid>,
    /// Last page shown for each profile.
    pub active_pages: BTreeMap<Uuid, Uuid>,
    pub server: ServerSettings,
    #[serde(default)]
    pub deck: DeckSettings,
    /// Folders of icon packs, read where they are.
    #[serde(default)]
    pub icon_folders: Vec<PathBuf>,
    /// Closing the editor leaves Decklet next to the clock.
    #[serde(default = "yes")]
    pub keep_running: bool,
    /// Shows the profile of the program being used.
    #[serde(default = "yes")]
    pub auto_profile: bool,
    /// Images per second, under the clock of the deck.
    #[serde(default)]
    pub shows_frames: bool,
}

fn yes() -> bool {
    true
}

/// Where the virtual deck is shown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckSettings {
    /// The deck fills this screen. None: an ordinary window.
    pub screen: Option<ScreenChoice>,
    /// Shown again at the next start.
    pub is_open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenChoice {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSettings {
    pub lan_enabled: bool,
    pub port: u16,
    pub token: String,
}

/// Every change to the deck goes through one of these, whatever its origin.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum Command {
    #[serde(rename = "profile.create")]
    ProfileCreate { name: String },
    #[serde(rename = "profile.rename")]
    ProfileRename { profile_id: Uuid, name: String },
    #[serde(rename = "profile.delete")]
    ProfileDelete { profile_id: Uuid },
    #[serde(rename = "profile.activate")]
    ProfileActivate { profile_id: Uuid },
    #[serde(rename = "profile.setApps")]
    ProfileSetApps { apps: Vec<AppRule> },
    #[serde(rename = "history.undo")]
    Undo,
    #[serde(rename = "history.redo")]
    Redo,
    #[serde(rename = "grid.resize")]
    /// Only what changes: two quick choices must not undo each other.
    GridResize { columns: Option<u8>, rows: Option<u8> },
    #[serde(rename = "page.create")]
    PageCreate,
    #[serde(rename = "page.rename")]
    PageRename { page_id: Uuid, name: String },
    #[serde(rename = "page.setIcon")]
    /// None shows the number of the page again.
    PageSetIcon { page_id: Uuid, icon: Option<Icon> },
    #[serde(rename = "page.setAutoBack")]
    PageSetAutoBack { page_id: Uuid, seconds: Option<u8> },
    #[serde(rename = "page.delete")]
    PageDelete { page_id: Uuid },
    #[serde(rename = "page.activate")]
    PageActivate { page_id: Uuid },
    #[serde(rename = "key.assign")]
    KeyAssign { page_id: Uuid, position: Position, action_id: String },
    #[serde(rename = "key.move")]
    KeyMove { page_id: Uuid, from: Position, to: Position },
    #[serde(rename = "key.resize")]
    KeyResize { page_id: Uuid, position: Position, columns: u8, rows: u8 },
    #[serde(rename = "key.update")]
    KeyUpdate { page_id: Uuid, position: Position, patch: KeyPatch },
    #[serde(rename = "key.delete")]
    KeyDelete { page_id: Uuid, position: Position },
    #[serde(rename = "key.setGesture")]
    /// None removes the action of this gesture.
    KeySetGesture { page_id: Uuid, position: Position, gesture: Gesture, action: Option<KeyAction> },
    #[serde(rename = "key.pin")]
    KeyPin { page_id: Uuid, position: Position, pinned: bool },
    #[serde(rename = "key.copy")]
    KeyCopy { page_id: Uuid, position: Position },
    #[serde(rename = "key.paste")]
    KeyPaste { page_id: Uuid, position: Position },
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyPatch {
    pub title: Option<String>,
    pub icon: Option<Icon>,
    pub background: Option<String>,
    /// Replaces all the settings of the action.
    pub settings: Option<ActionSettings>,
}

impl KeyPatch {
    pub fn validate(&self) -> Result<(), String> {
        if self.title.as_ref().is_some_and(|title| title.chars().count() > MAX_TITLE) {
            return Err("Titre trop long.".into());
        }
        if self.background.as_ref().is_some_and(|color| !is_color(color)) {
            return Err("Couleur invalide.".into());
        }
        self.icon.as_ref().map_or(Ok(()), Icon::validate)
    }
}

impl Icon {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Emoji { value } if value.is_empty() || value.chars().count() > 16 => Err("Emoji invalide.".into()),
            Self::Image { file, .. } if !is_image_file(file) => Err("Image invalide.".into()),
            _ => Ok(()),
        }
    }
}

pub fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(format!("Le nom doit faire entre 1 et {MAX_NAME} caractères."));
    }
    Ok(name.to_owned())
}

fn is_color(text: &str) -> bool {
    text.strip_prefix('#').is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Images are named after their SHA-256. Also what keeps requests inside the images folder.
pub fn is_image_file(name: &str) -> bool {
    name.split_once('.').is_some_and(|(hash, extension)| {
        hash.len() == 64
            && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            && image_mime(extension).is_some()
    })
}

pub fn image_mime(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// Snapshot pushed to every view after each change.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckState {
    pub profiles: Vec<ProfileSummary>,
    pub profile: Profile,
    pub active_page_id: Uuid,
    /// Changes with each undo or redo: the forms must forget what they had.
    pub revision: u32,
    pub can_undo: bool,
    pub can_redo: bool,
    pub can_paste: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProfileSummary {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Ok,
    Alert,
}

/// What the core tells the outside world: editor window, virtual decks, and hardware later.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    State { state: DeckState },
    KeyDown { page_id: Uuid, position: Position },
    KeyUp { page_id: Uuid, position: Position },
    /// Result of an action, shown on the key like the SDK's showOk / showAlert.
    Feedback { key_id: Uuid, outcome: Outcome, message: String },
    Notice { message: String },
    /// Actions offered by the installed plugins.
    Catalog { actions: Vec<PluginAction> },
    /// What plugins show on their keys. Only holds the keys that changed.
    Displays { displays: Vec<Display> },
    Plugins { plugins: Vec<PluginInfo> },
    Discord { discord: DiscordState },
    Frames { frames: Option<FrameRate> },
}

/// Under the clock of the deck. Nothing in it: no game in front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct FrameRate {
    pub rate: Option<u16>,
    /// Of the slowest hundredth of the images.
    pub low: Option<u16>,
}

/// An action offered by a plugin.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAction {
    pub id: String,
    pub name: String,
    pub category: String,
    pub tooltip: String,
    /// Data URL.
    pub icon: Option<Arc<str>>,
    /// False for actions that only make sense in profiles shipped with the plugin.
    pub is_listed: bool,
    pub user_title_enabled: bool,
    pub has_inspector: bool,
}

/// The small lamp of a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Light {
    #[default]
    Off,
    /// In use: sharing, connected, playing.
    On,
    /// Cut: the whole key turns red.
    Alert,
}

/// A key that draws more than an icon and a text.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Widget {
    /// Sliders, side by side.
    Mixer { channels: Vec<Channel> },
    /// `cover` is a data URL.
    Player { title: String, artist: String, cover: Option<Arc<str>>, is_playing: bool, is_available: bool },
    /// `progress` goes from 1 to 0.
    Timer { text: String, progress: f32, phase: TimerPhase },
    /// Bars, or one number with its last values.
    Monitor { gauges: Vec<Gauge>, history: Vec<u8> },
    Board(Board),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TimerPhase {
    #[default]
    Idle,
    Running,
    Paused,
    Ringing,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub name: String,
    /// Place of the slider, from 0 to 1.
    pub volume: f32,
    /// What to write: Discord amplifies people up to 200 %.
    pub percent: u16,
    pub is_muted: bool,
    /// False while the program is closed.
    pub is_available: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gauge {
    pub name: String,
    /// From 0 to 100. None when this PC does not say.
    pub value: Option<f32>,
    pub text: String,
}

/// The whole PC at a glance.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub cpu: Chip,
    pub gpu: Chip,
    /// Memory, then disks.
    pub bars: Vec<Gauge>,
    pub traffic: Traffic,
    pub uptime: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chip {
    pub name: String,
    pub load: Option<f32>,
    pub temperature: Option<f32>,
    /// Power, then frequency or memory.
    pub details: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Traffic {
    pub down: String,
    pub up: String,
    pub history: Vec<u8>,
}

/// A button drawn inside a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KeyButton {
    Mute { index: u8 },
    Media { command: MediaCommand },
}

/// What an action shows on its key. The user's own title and icon come first.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub key_id: Uuid,
    pub title: String,
    /// Second line of the built-in actions: "80 %", "Coupé".
    pub status: String,
    /// Name of a drawing the interface knows, for the built-in actions.
    pub symbol: Option<&'static str>,
    pub light: Light,
    /// Faded: the state is unknown for now.
    pub is_dimmed: bool,
    /// Drawn in place of everything else.
    pub widget: Option<Widget>,
    /// Data URL, for the plugins.
    pub image: Option<Arc<str>>,
    pub show_title: bool,
    /// "top", "middle" or "bottom".
    pub title_alignment: String,
    pub title_color: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub status: PluginStatus,
    /// Why the plugin does not run.
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PluginStatus {
    Starting,
    Running,
    /// Crashed or silent; may start again by itself.
    Failing,
    Stopped,
}

/// Everything about plugins a window needs when it opens.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Presentation {
    pub actions: Vec<PluginAction>,
    pub displays: Vec<Display>,
    pub plugins: Vec<PluginInfo>,
    /// None: not wanted.
    pub frames: Option<FrameRate>,
}

/// What a deck sends to the core.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum DeckInput {
    KeyDown { page_id: Uuid, position: Position },
    KeyUp { page_id: Uuid, position: Position },
    ShowPage { page_id: Uuid },
    ShowProfile { profile_id: Uuid },
    /// A slider of a key, from 0 to 1.
    Slide { page_id: Uuid, position: Position, index: u8, value: f32 },
    Button { page_id: Uuid, position: Position, button: KeyButton },
}
