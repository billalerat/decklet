//! The heart of the app, independent of any window: state, key presses, and events.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use anyhow::Result;
use tokio::sync::{Notify, broadcast};
use uuid::Uuid;

use crate::{
    discord::{Discord, Endpoints},
    actions::{self, ActionResult, builtin},
    model::{
        ActionSettings, AppRule, Command, DeckInput, DeckSettings, DeckState, Display, Event, FrameRate, Key, Outcome, PluginAction, PluginInfo,
        Position, Presentation, Profile, ServerSettings, Settings,
    },
    pc::{self, Pc},
    press::Presses,
    store::{Clip, ConfigFiles, DeckStore},
    timers::Timers,
};

const SAVE_DELAY: Duration = Duration::from_millis(250);
const SAVE_RETRY: Duration = Duration::from_secs(3);
const EVENT_BUFFER: usize = 1024;
const TEST_PRESS: Duration = Duration::from_millis(80);

pub struct Core {
    /// For the tasks that outlive a call.
    own: Weak<Self>,
    store: Mutex<DeckStore>,
    events: broadcast::Sender<Event>,
    changed: Notify,
    http: reqwest::Client,
    discord: Discord,
    pc: Pc,
    timers: Timers,
    presses: Presses,
    sequence: tokio::sync::Mutex<()>,
    plugins: Mutex<PluginView>,
}

/// What the plugin host last published, for the windows that open later.
#[derive(Default)]
struct PluginView {
    actions: Vec<PluginAction>,
    displays: HashMap<Uuid, Display>,
    plugins: Vec<PluginInfo>,
    frames: Option<FrameRate>,
}

impl Core {
    #[cfg(test)]
    pub fn open(config_folder: PathBuf) -> Result<Arc<Self>> {
        Self::open_with(config_folder, Endpoints::default())
    }

    pub fn open_with(config_folder: PathBuf, discord: Endpoints) -> Result<Arc<Self>> {
        let http = reqwest::Client::builder().user_agent("Decklet").build()?;
        let store = DeckStore::load(ConfigFiles::open(config_folder.clone())?)?;
        Ok(Arc::new_cyclic(|own| Self {
            own: Weak::clone(own),
            discord: Discord::new(config_folder.join("discord.json"), http.clone(), discord),
            store: Mutex::new(store),
            events: broadcast::channel(EVENT_BUFFER).0,
            changed: Notify::new(),
            http,
            pc: Pc::new(),
            timers: Timers::default(),
            presses: Presses::default(),
            sequence: tokio::sync::Mutex::default(),
            plugins: Mutex::default(),
        }))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn discord(&self) -> &Discord {
        &self.discord
    }

    pub fn pc(&self) -> &Pc {
        &self.pc
    }

    pub fn timers(&self) -> &Timers {
        &self.timers
    }

    pub(crate) fn presses(&self) -> &Presses {
        &self.presses
    }

    /// Held by the action that types several keys in a row.
    pub async fn sequence(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.sequence.lock().await
    }

    pub fn app_rules(&self) -> Vec<(Uuid, Vec<AppRule>)> {
        let store = self.store();
        if store.has_auto_profile() { store.app_rules() } else { Vec::new() }
    }

    pub fn has_auto_profile(&self) -> bool {
        self.store().has_auto_profile()
    }

    pub fn active_profile_id(&self) -> Uuid {
        self.store().active_profile().id
    }

    pub fn find_key(&self, page_id: Uuid, position: Position) -> Option<Key> {
        self.store().find_key(page_id, position).cloned()
    }

    pub fn import_profile(&self, profile: Profile) {
        self.change(|store| store.import_profile(profile));
    }

    pub fn import_key(&self, clip: Clip, page_id: Uuid, position: Position) -> Result<(), String> {
        self.change(|store| store.import_key(clip, page_id, position))
    }

    fn change<T>(&self, change: impl FnOnce(&mut DeckStore) -> T) -> T {
        let mut store = self.store();
        let result = change(&mut store);
        // Sent under the lock, so that views receive the states in order.
        self.emit(Event::State { state: store.state() });
        drop(store);
        self.changed.notify_one();
        result
    }

    pub fn publish_discord(&self) {
        self.emit(Event::Discord { discord: self.discord.state() });
    }

    pub fn files(&self) -> ConfigFiles {
        self.store().files().clone()
    }

    pub fn state(&self) -> DeckState {
        self.store().state()
    }

    pub fn server_settings(&self) -> ServerSettings {
        self.store().server().clone()
    }

    pub fn set_lan_enabled(&self, enabled: bool) {
        self.store().set_lan_enabled(enabled);
        self.changed.notify_one();
    }

    pub fn deck_settings(&self) -> DeckSettings {
        self.store().deck().clone()
    }

    pub fn icon_folders(&self) -> Vec<PathBuf> {
        self.store().icon_folders().to_vec()
    }

    pub fn keeps_running(&self) -> bool {
        self.store().keeps_running()
    }

    pub fn edit_settings(&self, edit: impl FnOnce(&mut Settings)) {
        self.store().edit_settings(edit);
        self.changed.notify_one();
    }

    pub fn dispatch(&self, command: Command) -> Result<(), String> {
        let mut store = self.store();
        store.dispatch(command)?;
        // Sent under the lock, so that views receive the states in order.
        self.emit(Event::State { state: store.state() });
        drop(store);
        self.changed.notify_one();
        Ok(())
    }

    /// Entry point of every deck: virtual today, hardware in step 4.
    pub fn handle_input(self: &Arc<Self>, input: DeckInput) {
        match input {
            DeckInput::KeyDown { page_id, position } => {
                self.key_down(page_id, position);
            }
            DeckInput::KeyUp { page_id, position } => self.key_up(page_id, position),
            DeckInput::ShowPage { page_id } => {
                if let Err(error) = self.dispatch(Command::PageActivate { page_id }) {
                    log::warn!("page not shown: {error}");
                }
            }
            DeckInput::ShowProfile { profile_id } => {
                if let Err(error) = self.dispatch(Command::ProfileActivate { profile_id }) {
                    log::warn!("profile not shown: {error}");
                }
            }
            DeckInput::Slide { page_id, position, index, value } => {
                let Some(key) = self.store().find_key(page_id, position).cloned() else { return };
                let core = Arc::clone(self);
                tokio::spawn(async move { pc::keys::slide(&core, &key, index.into(), value).await });
            }
            DeckInput::Button { page_id, position, button } => {
                let Some(key) = self.store().find_key(page_id, position).cloned() else { return };
                let core = Arc::clone(self);
                tokio::spawn(async move {
                    if let Err(message) = pc::keys::press_button(&core, &key, button).await {
                        core.show_outcome(key.id, Outcome::Alert, message);
                    }
                });
            }
        }
    }

    /// Runs the action of a key, and shows the outcome on it.
    pub async fn run_key(&self, page_id: Uuid, position: Position) -> ActionResult {
        let key = self.find_key(page_id, position).ok_or("Cette case est vide.")?;
        let result = self.run(&key).await;
        if result.is_ok() && ![builtin::FOLDER, builtin::BACK, builtin::PAGE].contains(&key.action_id.as_str()) {
            self.leave_folder_later(page_id);
        }
        result
    }

    /// Runs the action of a key, or another one in its name.
    pub(crate) async fn run(&self, key: &Key) -> ActionResult {
        let result = actions::execute(self, key).await;
        let (outcome, message) = match &result {
            Ok(message) => (Outcome::Ok, message.clone()),
            Err(message) => (Outcome::Alert, message.clone()),
        };
        self.emit(Event::Feedback { key_id: key.id, outcome, message });
        result
    }

    /// Closes a folder made for one press at a time, unless the user went elsewhere meanwhile.
    fn leave_folder_later(&self, page_id: Uuid) {
        let folder = self.store().active_profile().page(page_id).and_then(|page| page.auto_back.zip(page.parent_id));
        let (Some((seconds, parent)), Some(core)) = (folder, self.own.upgrade()) else { return };
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(seconds.into())).await;
            if core.store().active_page_id() == page_id {
                let _ = core.dispatch(Command::PageActivate { page_id: parent });
            }
        });
    }

    /// Presses a key from the editor.
    pub async fn test_key(&self, page_id: Uuid, position: Position) -> ActionResult {
        let key = self.store().find_key(page_id, position).cloned().ok_or("Cette case est vide.")?;
        if !self.is_plugin_action(&key.action_id) {
            return self.run_key(page_id, position).await;
        }
        self.emit(Event::KeyDown { page_id, position });
        tokio::time::sleep(TEST_PRESS).await;
        self.emit(Event::KeyUp { page_id, position });
        Ok(String::new())
    }

    pub(crate) fn is_plugin_action(&self, action_id: &str) -> bool {
        builtin::find(action_id).is_none() && self.plugins().actions.iter().any(|action| action.id == action_id)
    }

    /// True when a key of the current profile is of this kind.
    pub fn shows(&self, is_wanted: impl Fn(&Key) -> bool) -> bool {
        self.store().active_profile().pages.iter().flat_map(|page| page.keys.values()).any(is_wanted)
    }

    /// The keys of the current profile that are of this kind.
    pub fn keys(&self, is_wanted: impl Fn(&Key) -> bool) -> Vec<Key> {
        let store = self.store();
        store.active_profile().pages.iter().flat_map(|page| page.keys.values()).filter(|key| is_wanted(key)).cloned().collect()
    }

    pub fn key(&self, id: Uuid) -> Option<Key> {
        self.store().key(id).cloned()
    }

    /// Changes made by plugins, outside the commands of the user.
    pub fn edit_key(&self, id: Uuid, edit: impl FnOnce(&mut Key)) {
        let mut store = self.store();
        if store.edit_key(id, edit) {
            self.emit(Event::State { state: store.state() });
            drop(store);
            self.changed.notify_one();
        }
    }

    pub fn plugin_settings(&self, plugin: &str) -> ActionSettings {
        self.store().plugin_settings(plugin)
    }

    pub fn set_plugin_settings(&self, plugin: &str, settings: ActionSettings) {
        self.store().set_plugin_settings(plugin, settings);
        self.changed.notify_one();
    }

    pub fn presentation(&self) -> Presentation {
        let view = self.plugins();
        Presentation {
            actions: view.actions.clone(),
            displays: view.displays.values().cloned().collect(),
            plugins: view.plugins.clone(),
            frames: view.frames,
        }
    }

    /// Under the clock of the deck. None hides them.
    pub(crate) fn show_frames(&self, frames: Option<FrameRate>) {
        if std::mem::replace(&mut self.plugins().frames, frames) != frames {
            self.emit(Event::Frames { frames });
        }
    }

    pub fn shows_frames(&self) -> bool {
        self.store().shows_frames()
    }

    pub fn set_catalog(&self, actions: Vec<PluginAction>) {
        self.store().set_plugin_actions(actions.iter().map(|action| action.id.clone()).collect());
        self.plugins().actions.clone_from(&actions);
        self.emit(Event::Catalog { actions });
    }

    pub fn set_plugins(&self, plugins: Vec<PluginInfo>) {
        self.plugins().plugins.clone_from(&plugins);
        self.emit(Event::Plugins { plugins });
    }

    /// Publishes only what really changed: plugins often send the same thing again.
    pub fn show(&self, displays: Vec<Display>) {
        let mut view = self.plugins();
        let displays: Vec<_> =
            displays.into_iter().filter(|display| view.displays.get(&display.key_id) != Some(display)).collect();
        if displays.is_empty() {
            return;
        }
        view.displays.extend(displays.iter().map(|display| (display.key_id, display.clone())));
        self.emit(Event::Displays { displays });
    }

    /// Forgets the keys that no longer exist.
    pub fn retain_displays(&self, keep: impl Fn(Uuid) -> bool) {
        self.plugins().displays.retain(|id, _| keep(*id));
    }

    pub fn show_outcome(&self, key_id: Uuid, outcome: Outcome, message: String) {
        self.emit(Event::Feedback { key_id, outcome, message });
    }

    /// Next or previous page at the same level, going round.
    pub fn neighbour_page(&self, forward: bool) -> Uuid {
        let store = self.store();
        let profile = store.active_profile();
        let mut current = store.active_page_id();
        // Inside a folder, "next" means the page after the one that holds the folder.
        while let Some(parent) = profile.page(current).and_then(|page| page.parent_id) {
            current = parent;
        }
        let pages: Vec<Uuid> = profile.root_pages().map(|page| page.id).collect();
        let index = pages.iter().position(|id| *id == current).unwrap_or(0);
        let step = if forward { 1 } else { pages.len() - 1 };
        pages[(index + step) % pages.len()]
    }

    /// The page that holds the folder currently shown.
    pub fn parent_page(&self) -> Option<Uuid> {
        let store = self.store();
        store.active_profile().page(store.active_page_id())?.parent_id
    }

    /// Saves shortly after each change, and keeps trying while the disk refuses.
    pub async fn save_loop(self: Arc<Self>) {
        loop {
            self.changed.notified().await;
            tokio::time::sleep(SAVE_DELAY).await;
            let mut reported = false;
            while let Err(error) = self.flush() {
                log::error!("save failed: {error:#}");
                if !reported {
                    reported = true;
                    self.emit(Event::Notice {
                        message: "Enregistrement impossible pour le moment. Nouvel essai automatique.".into(),
                    });
                }
                tokio::time::sleep(SAVE_RETRY).await;
            }
        }
    }

    pub fn flush(&self) -> Result<()> {
        self.store().flush()
    }

    pub(crate) fn emit(&self, event: Event) {
        let _ = self.events.send(event); // fails only when nobody listens
    }

    fn plugins(&self) -> MutexGuard<'_, PluginView> {
        self.plugins.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn store(&self) -> MutexGuard<'_, DeckStore> {
        // Commands validate before they write, so the data is still sound after a panic.
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
