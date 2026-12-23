mod files;
mod history;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use anyhow::Result;
use uuid::Uuid;

pub use files::{ConfigFiles, MAX_IMAGE_BYTES};
pub use history::Clip;
use history::History;

use crate::{
    actions::{self, builtin},
    model::{
        ActionSettings, AppRule, Command, DeckSettings, DeckState, Gesture, Grid, Icon, Key, Page, Position, Profile, ProfileSummary, ServerSettings, Settings,
        Size, clean_name,
    },
};

pub const DEFAULT_PORT: u16 = 38417;
const PLUGIN_BACKGROUND: &str = builtin::GRAPHITE;

type CommandResult<T = ()> = Result<T, String>;

/// Single source of truth for profiles, pages and keys. Changes stay in memory until `flush`.
pub struct DeckStore {
    files: ConfigFiles,
    profiles: HashMap<Uuid, Profile>,
    settings: Settings,
    dirty_profiles: HashSet<Uuid>,
    deleted_profiles: HashSet<Uuid>,
    settings_dirty: bool,
    /// Actions of the installed plugins, accepted by `KeyAssign`.
    plugin_actions: HashSet<String>,
    /// Settings shared by all the keys of a plugin, read on first use.
    plugin_settings: HashMap<String, ActionSettings>,
    dirty_plugins: HashSet<String>,
    history: History,
    /// The key copied last.
    clip: Option<Clip>,
}

impl DeckStore {
    pub fn load(files: ConfigFiles) -> Result<Self> {
        let saved = files.read_settings()?;
        let mut store = Self {
            settings_dirty: saved.is_none(),
            settings: saved.unwrap_or_else(default_settings),
            profiles: HashMap::new(),
            dirty_profiles: HashSet::new(),
            deleted_profiles: HashSet::new(),
            plugin_actions: HashSet::new(),
            plugin_settings: HashMap::new(),
            dirty_plugins: HashSet::new(),
            history: History::default(),
            clip: None,
            files,
        };
        for mut profile in store.files.read_profiles()? {
            if repair(&mut profile) {
                store.dirty_profiles.insert(profile.id);
            }
            store.profiles.insert(profile.id, profile);
        }
        // Reconcile the order with the files really present (added or removed by hand).
        let profiles = &store.profiles;
        store.settings.profile_order.retain(|id| profiles.contains_key(id));
        let mut added: Vec<_> = profiles.values().filter(|profile| !store.settings.profile_order.contains(&profile.id)).collect();
        added.sort_by_key(|profile| (profile.name.to_lowercase(), profile.id));
        store.settings.profile_order.extend(added.iter().map(|profile| profile.id));
        if store.profiles.is_empty() {
            store.add_profile("Par défaut".into());
        }
        Ok(store)
    }

    pub fn files(&self) -> &ConfigFiles {
        &self.files
    }

    pub fn state(&self) -> DeckState {
        let profile = self.active_profile().clone();
        DeckState {
            profiles: self
                .settings
                .profile_order
                .iter()
                .filter_map(|id| self.profiles.get(id))
                .map(|profile| ProfileSummary { id: profile.id, name: profile.name.clone() })
                .collect(),
            active_page_id: self.active_page_id(),
            profile,
            revision: self.history.revision,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
            can_paste: self.clip.is_some(),
        }
    }

    pub fn server(&self) -> &ServerSettings {
        &self.settings.server
    }

    pub fn deck(&self) -> &DeckSettings {
        &self.settings.deck
    }

    pub fn icon_folders(&self) -> &[PathBuf] {
        &self.settings.icon_folders
    }

    pub fn keeps_running(&self) -> bool {
        self.settings.keep_running
    }

    pub fn edit_settings(&mut self, edit: impl FnOnce(&mut Settings)) {
        edit(&mut self.settings);
        self.settings_dirty = true;
    }

    pub fn set_lan_enabled(&mut self, enabled: bool) {
        self.settings.server.lan_enabled = enabled;
        self.settings_dirty = true;
    }

    /// Looks a key up in the active profile, pinned ones included.
    pub fn find_key(&self, page_id: Uuid, position: Position) -> Option<&Key> {
        let profile = self.active_profile();
        profile.page(profile.locate(page_id, position)?)?.keys.get(&position)
    }

    /// The page to change when the user changes what they see at a position.
    fn home_of(&self, page_id: Uuid, position: Position) -> Uuid {
        self.active_profile().locate(page_id, position).unwrap_or(page_id)
    }

    pub fn set_plugin_actions(&mut self, actions: HashSet<String>) {
        self.plugin_actions = actions;
    }

    /// Looks a key up by id, in every profile: plugins may answer after the page changed.
    pub fn key(&self, id: Uuid) -> Option<&Key> {
        self.profiles.values().flat_map(|profile| &profile.pages).flat_map(|page| page.keys.values()).find(|key| key.id == id)
    }

    /// Returns false when the key no longer exists.
    pub fn edit_key(&mut self, id: Uuid, edit: impl FnOnce(&mut Key)) -> bool {
        for profile in self.profiles.values_mut() {
            let mut keys = profile.pages.iter_mut().flat_map(|page| page.keys.values_mut());
            if let Some(key) = keys.find(|key| key.id == id) {
                edit(key);
                self.dirty_profiles.insert(profile.id);
                return true;
            }
        }
        false
    }

    pub fn plugin_settings(&mut self, plugin: &str) -> ActionSettings {
        if let Some(settings) = self.plugin_settings.get(plugin) {
            return settings.clone();
        }
        let settings = self.files.read_plugin_settings(plugin).unwrap_or_else(|error| {
            log::error!("settings of {plugin} not read: {error:#}");
            None
        });
        self.plugin_settings.entry(plugin.to_owned()).or_insert(settings.unwrap_or_default()).clone()
    }

    pub fn set_plugin_settings(&mut self, plugin: &str, settings: ActionSettings) {
        self.plugin_settings.insert(plugin.to_owned(), settings);
        self.dirty_plugins.insert(plugin.to_owned());
    }

    pub fn active_profile(&self) -> &Profile {
        &self.profiles[&self.active_profile_id()]
    }

    /// Falls back to the first page when the saved one no longer exists.
    pub fn active_page_id(&self) -> Uuid {
        let profile = self.active_profile();
        self.settings
            .active_pages
            .get(&profile.id)
            .and_then(|id| profile.page(*id))
            .or_else(|| profile.root_pages().next())
            .expect("a profile always has a root page")
            .id
    }

    /// Writes pending changes. What fails stays marked as pending.
    pub fn flush(&mut self) -> Result<()> {
        for id in self.dirty_profiles.iter().copied().collect::<Vec<_>>() {
            if let Some(profile) = self.profiles.get(&id) {
                self.files.write_profile(profile)?;
            }
            self.dirty_profiles.remove(&id);
        }
        if self.settings_dirty {
            self.files.write_settings(&self.settings)?;
            self.settings_dirty = false;
        }
        for plugin in self.dirty_plugins.iter().cloned().collect::<Vec<_>>() {
            if let Some(settings) = self.plugin_settings.get(&plugin) {
                self.files.write_plugin_settings(&plugin, settings)?;
            }
            self.dirty_plugins.remove(&plugin);
        }
        for id in self.deleted_profiles.iter().copied().collect::<Vec<_>>() {
            self.files.delete_profile(id)?;
            self.deleted_profiles.remove(&id);
        }
        Ok(())
    }

    /// Errors are messages for the user. A refused command changes nothing.
    pub fn dispatch(&mut self, command: Command) -> CommandResult {
        let before = self.prepare(&command);
        self.apply(command)?;
        self.keep(before);
        Ok(())
    }

    /// Adds a profile made elsewhere, and shows it.
    pub fn import_profile(&mut self, mut profile: Profile) {
        let before = self.prepare(&Command::ProfileCreate { name: String::new() });
        repair(&mut profile);
        self.insert_profile(profile);
        self.keep(before);
    }

    /// Puts a key made elsewhere on a page.
    pub fn import_key(&mut self, clip: Clip, page_id: Uuid, position: Position) -> CommandResult {
        let before = self.prepare(&Command::KeyPaste { page_id, position });
        self.place_clip(clip, page_id, position)?;
        self.keep(before);
        Ok(())
    }

    /// The programs of every profile, in order.
    pub fn app_rules(&self) -> Vec<(Uuid, Vec<AppRule>)> {
        let profiles = self.settings.profile_order.iter().filter_map(|id| self.profiles.get(id));
        // A page may have been deleted since.
        let rules = |profile: &Profile| {
            let rule = |rule: &AppRule| AppRule { page_id: rule.page_id.filter(|id| profile.page(*id).is_some()), ..rule.clone() };
            profile.apps.iter().map(rule).collect()
        };
        profiles.filter(|profile| !profile.apps.is_empty()).map(|profile| (profile.id, rules(profile))).collect()
    }

    pub fn has_auto_profile(&self) -> bool {
        self.settings.auto_profile
    }

    pub fn shows_frames(&self) -> bool {
        self.settings.shows_frames
    }

    fn apply(&mut self, command: Command) -> CommandResult {
        match command {
            Command::Undo => self.undo()?,
            Command::Redo => self.redo()?,
            Command::KeyCopy { page_id, position } => self.copy_key(page_id, position)?,
            Command::KeyPaste { page_id, position } => self.paste_key(page_id, position)?,
            Command::KeySetGesture { page_id, position, gesture, action } => {
                if action.as_ref().is_some_and(|action| !builtin::can_be_a_step(&action.action_id)) {
                    return Err("Cette action demande une touche à elle.".into());
                }
                let home = self.home_of(page_id, position);
                let key = self.edit_page(home)?.keys.get_mut(&position).ok_or("Cette case est vide.")?;
                match gesture {
                    Gesture::Double => key.double = action,
                    Gesture::Long => key.long = action,
                }
            }
            Command::KeyPin { page_id, position, pinned } => {
                let home = self.home_of(page_id, position);
                self.edit_page(home)?.keys.get_mut(&position).ok_or("Cette case est vide.")?.pinned = pinned;
            }
            Command::ProfileSetApps { apps } => {
                if apps.len() > 40 || apps.iter().any(|rule| rule.app.trim().is_empty() || rule.app.len() > 260) {
                    return Err("Liste d’applications invalide.".into());
                }
                self.edit_profile().apps = apps;
            }
            Command::PageSetAutoBack { page_id, seconds } => {
                let page = self.edit_page(page_id)?;
                if page.parent_id.is_none() {
                    return Err("Seul un dossier peut se refermer.".into());
                }
                page.auto_back = seconds.map(|seconds| seconds.min(60));
            }
            Command::ProfileCreate { name } => {
                let name = clean_name(&name)?;
                self.add_profile(name);
            }
            Command::ProfileRename { profile_id, name } => {
                let name = clean_name(&name)?;
                self.profiles.get_mut(&profile_id).ok_or("Profil introuvable.")?.name = name;
                self.dirty_profiles.insert(profile_id);
            }
            Command::ProfileDelete { profile_id } => self.delete_profile(profile_id)?,
            Command::ProfileActivate { profile_id } => {
                if !self.profiles.contains_key(&profile_id) {
                    return Err("Profil introuvable.".into());
                }
                self.settings.active_profile_id = Some(profile_id);
                self.settings_dirty = true;
            }
            Command::GridResize { columns, rows } => {
                let current = self.active_profile().grid;
                let grid = Grid { columns: columns.unwrap_or(current.columns), rows: rows.unwrap_or(current.rows) };
                if !grid.is_valid() {
                    return Err("Taille de grille invalide.".into());
                }
                // Keys left outside a smaller grid are kept, and come back when it grows again.
                self.edit_profile().grid = grid;
            }
            Command::PageCreate => {
                let profile = self.edit_profile();
                let page = Page::new(next_page_name(profile), None);
                let id = page.id;
                profile.pages.push(page);
                self.show_page(id);
            }
            Command::PageRename { page_id, name } => {
                let name = clean_name(&name)?;
                self.edit_page(page_id)?.name = name;
            }
            Command::PageSetIcon { page_id, icon } => {
                icon.as_ref().map_or(Ok(()), Icon::validate)?;
                self.edit_page(page_id)?.icon = icon;
            }
            Command::PageDelete { page_id } => self.delete_page(page_id)?,
            Command::PageActivate { page_id } => {
                self.active_profile().page(page_id).ok_or("Page introuvable.")?;
                self.show_page(page_id);
            }
            Command::KeyAssign { page_id, position, action_id } => self.assign_key(page_id, position, action_id)?,
            Command::KeyMove { page_id, from, to } => self.move_key(page_id, from, to)?,
            Command::KeyResize { page_id, position, columns, rows } => {
                let grid = self.active_profile().grid;
                let page_id = self.home_of(page_id, position);
                let page = self.active_profile().page(page_id).ok_or("Page introuvable.")?;
                let mut key = page.keys.get(&position).ok_or("Cette case est vide.")?.clone();
                key.size = Size { columns, rows };
                if !key.size.is_valid() || !key.fits(position, grid) {
                    return Err("La touche sortirait de la grille.".into());
                }
                if page.keys.iter().any(|(at, other)| *at != position && key.overlaps(position, other, *at)) {
                    return Err("Pas assez de place : libère d’abord les cases voisines.".into());
                }
                self.edit_page(page_id)?.keys.insert(position, key);
            }
            Command::KeyUpdate { page_id, position, patch } => {
                patch.validate()?;
                let home = self.home_of(page_id, position);
                let page = self.edit_page(home)?;
                let key = page.keys.get_mut(&position).ok_or("Cette case est vide.")?;
                // The page behind a folder key belongs to that key: it is not a free setting.
                if patch.settings.is_some() && key.action_id == builtin::FOLDER {
                    return Err("Le contenu d’un dossier ne se change pas ainsi.".into());
                }
                if let Some(title) = patch.title {
                    key.title = title;
                }
                if let Some(icon) = patch.icon {
                    key.icon = icon;
                }
                if let Some(background) = patch.background {
                    key.background = background;
                }
                if let Some(settings) = patch.settings {
                    key.settings = settings;
                }
            }
            Command::KeyDelete { page_id, position } => {
                let home = self.home_of(page_id, position);
                if let Some(key) = self.edit_page(home)?.keys.remove(&position) {
                    self.delete_folder_of(&key);
                }
            }
        }
        Ok(())
    }

    fn assign_key(&mut self, page_id: Uuid, position: Position, action_id: String) -> CommandResult {
        self.require_inside_grid(position)?;
        let page_id = self.home_of(page_id, position);
        let page = self.active_profile().page(page_id).ok_or("Page introuvable.")?;
        if covering(page, position).is_some_and(|at| at != position) {
            return Err("Une touche plus grande occupe cette case.".into());
        }
        let background = default_background(&action_id);
        if background.is_none() && !self.plugin_actions.contains(&action_id) {
            return Err("Action inconnue.".into());
        }
        let previous = self.edit_page(page_id)?.keys.remove(&position);
        let mut key = Key {
            id: Uuid::new_v4(),
            title: String::new(),
            icon: Icon::Default,
            background: background.unwrap_or(PLUGIN_BACKGROUND).into(),
            size: Size::default(),
            settings: actions::default_settings(&action_id),
            action_id,
            state: 0,
            double: None,
            long: None,
            pinned: false,
            resources: ActionSettings::new(),
        };
        if let Some(previous) = previous {
            // A new action keeps the look of the key, except the default colour of the old one.
            if default_background(&previous.action_id).unwrap_or(PLUGIN_BACKGROUND) != previous.background {
                key.background.clone_from(&previous.background);
            }
            key.title.clone_from(&previous.title);
            key.icon.clone_from(&previous.icon);
            key.size = previous.size;
            key.pinned = previous.pinned;
            self.delete_folder_of(&previous);
        }
        let profile = self.edit_profile();
        if key.action_id == builtin::FOLDER {
            create_folder(profile, page_id, &mut key);
        }
        let grid = profile.grid;
        let page = profile.page_mut(page_id).ok_or("Page introuvable.")?;
        if key.size == Size::default() {
            let normal = std::mem::replace(&mut key.size, builtin::preferred_size(&key.action_id));
            if !key.fits(position, grid) || page.keys.iter().any(|(at, other)| key.overlaps(position, other, *at)) {
                key.size = normal;
            }
        }
        page.keys.insert(position, key);
        Ok(())
    }

    /// Moves a key, or swaps it with the one it lands on when both have room.
    fn move_key(&mut self, page_id: Uuid, from: Position, to: Position) -> CommandResult {
        self.require_inside_grid(to)?;
        let page_id = self.home_of(page_id, from);
        let grid = self.active_profile().grid;
        let page = self.active_profile().page(page_id).ok_or("Page introuvable.")?;
        let moved = page.keys.get(&from).ok_or("Cette case est vide.")?;
        // Dropped too close to the edge, a large key slides back inside.
        let to = Position {
            column: to.column.min(grid.columns.saturating_sub(moved.size.columns)),
            row: to.row.min(grid.rows.saturating_sub(moved.size.rows)),
        };
        if !moved.fits(to, grid) {
            return Err("La touche sortirait de la grille.".into());
        }
        let hit: Vec<(Position, &Key)> = page
            .keys
            .iter()
            .filter(|(at, key)| **at != from && moved.overlaps(to, key, **at))
            .map(|(at, key)| (*at, key))
            .collect();
        let replaced = match hit[..] {
            [] => None,
            [(at, key)] => {
                let is_free = page.keys.iter().all(|(other, neighbour)| {
                    *other == from || *other == at || !key.overlaps(from, neighbour, *other)
                });
                if !is_free || !key.fits(from, grid) || key.overlaps(from, moved, to) {
                    return Err("Pas assez de place pour échanger ces touches.".into());
                }
                Some(at)
            }
            _ => return Err("Pas assez de place ici.".into()),
        };
        let page = self.edit_page(page_id)?;
        let replaced = replaced.and_then(|at| page.keys.remove(&at));
        let moved = page.keys.remove(&from).expect("checked above");
        page.keys.insert(to, moved);
        if let Some(key) = replaced {
            page.keys.insert(from, key);
        }
        Ok(())
    }

    fn delete_page(&mut self, page_id: Uuid) -> CommandResult {
        let profile = self.active_profile();
        let page = profile.page(page_id).ok_or("Page introuvable.")?;
        if page.parent_id.is_some() {
            return Err("Supprime plutôt la touche qui ouvre ce dossier.".into());
        }
        let roots: Vec<Uuid> = profile.root_pages().map(|page| page.id).collect();
        if roots.len() == 1 {
            return Err("Un profil doit garder au moins une page.".into());
        }
        let index = roots.iter().position(|id| *id == page_id).unwrap_or(0);
        let neighbour = if index == 0 { roots[1] } else { roots[index - 1] };
        self.delete_page_tree(page_id, neighbour);
        Ok(())
    }

    fn delete_folder_of(&mut self, key: &Key) {
        let Some(page_id) = folder_page(key) else { return };
        let Some(parent) = self.active_profile().page(page_id).and_then(|page| page.parent_id) else { return };
        self.delete_page_tree(page_id, parent);
    }

    /// Deletes a page and the folders inside it. Shows `fallback` if one of them was on screen.
    fn delete_page_tree(&mut self, page_id: Uuid, fallback: Uuid) {
        let shown = self.active_page_id();
        let profile = self.edit_profile();
        let mut doomed = vec![page_id];
        let mut index = 0;
        while let Some(parent) = doomed.get(index).copied() {
            doomed.extend(profile.pages.iter().filter(|page| page.parent_id == Some(parent)).map(|page| page.id));
            index += 1;
        }
        // A pinned key belongs to all the pages: it moves to another one instead of leaving with this one.
        let pinned: Vec<(Position, Key)> = profile
            .pages
            .iter_mut()
            .filter(|page| doomed.contains(&page.id) && page.parent_id.is_none())
            .flat_map(|page| page.keys.iter().filter(|(_, key)| key.pinned).map(|(at, key)| (*at, key.clone())).collect::<Vec<_>>())
            .collect();
        profile.pages.retain(|page| !doomed.contains(&page.id));
        for (position, key) in pinned.into_iter().filter(|(_, key)| key.action_id != builtin::FOLDER) {
            let has_room = |page: &&mut Page| page.keys.iter().all(|(at, other)| !key.overlaps(position, other, *at));
            if let Some(page) = profile.pages.iter_mut().filter(|page| page.parent_id.is_none()).find(has_room) {
                page.keys.insert(position, key);
            }
        }
        if doomed.contains(&shown) {
            self.show_page(fallback);
        }
    }

    fn add_profile(&mut self, name: String) {
        let profile = Profile {
            version: 1,
            id: Uuid::new_v4(),
            name,
            grid: Grid { columns: 5, rows: 3 },
            apps: Vec::new(),
            pages: vec![Page::new("Page 1".into(), None)],
        };
        self.insert_profile(profile);
    }

    fn insert_profile(&mut self, profile: Profile) {
        self.settings.profile_order.push(profile.id);
        self.settings.active_profile_id = Some(profile.id);
        self.settings_dirty = true;
        self.dirty_profiles.insert(profile.id);
        self.profiles.insert(profile.id, profile);
    }

    fn delete_profile(&mut self, id: Uuid) -> CommandResult {
        if !self.profiles.contains_key(&id) {
            return Err("Profil introuvable.".into());
        }
        if self.profiles.len() == 1 {
            return Err("Il doit rester au moins un profil.".into());
        }
        self.profiles.remove(&id);
        self.dirty_profiles.remove(&id);
        self.deleted_profiles.insert(id);
        self.settings.profile_order.retain(|other| *other != id);
        self.settings.active_pages.remove(&id);
        self.settings_dirty = true;
        Ok(())
    }

    fn active_profile_id(&self) -> Uuid {
        self.settings
            .active_profile_id
            .filter(|id| self.profiles.contains_key(id))
            .or_else(|| self.settings.profile_order.first().copied())
            .expect("there is always at least one profile")
    }

    fn edit_profile(&mut self) -> &mut Profile {
        let id = self.active_profile_id();
        self.dirty_profiles.insert(id);
        self.profiles.get_mut(&id).expect("the active profile exists")
    }

    fn edit_page(&mut self, id: Uuid) -> CommandResult<&mut Page> {
        self.active_profile().page(id).ok_or("Page introuvable.")?;
        Ok(self.edit_profile().page_mut(id).expect("checked above"))
    }

    fn show_page(&mut self, page_id: Uuid) {
        self.settings.active_pages.insert(self.active_profile_id(), page_id);
        self.settings_dirty = true;
    }

    fn require_inside_grid(&self, position: Position) -> CommandResult {
        if self.active_profile().grid.contains(position) { Ok(()) } else { Err("Case hors de la grille.".into()) }
    }
}

fn default_background(action_id: &str) -> Option<&'static str> {
    builtin::find(action_id).map(|action| action.background)
}

/// Position of the key that covers a cell.
fn covering(page: &Page, cell: Position) -> Option<Position> {
    page.keys
        .iter()
        .find(|(at, key)| {
            (at.column..).take(key.size.columns.into()).any(|column| column == cell.column)
                && (at.row..).take(key.size.rows.into()).any(|row| row == cell.row)
        })
        .map(|(at, _)| *at)
}

/// The page opened by a folder key.
pub fn folder_page(key: &Key) -> Option<Uuid> {
    if key.action_id != builtin::FOLDER {
        return None;
    }
    key.settings.get("pageId")?.as_str()?.parse().ok()
}

/// Creates the page behind a folder key, with a "back" key in its first cell.
fn create_folder(profile: &mut Profile, parent_id: Uuid, key: &mut Key) {
    let mut page = Page::new("Dossier".into(), Some(parent_id));
    page.keys.insert(
        Position { column: 0, row: 0 },
        Key {
            id: Uuid::new_v4(),
            action_id: builtin::BACK.into(),
            title: String::new(),
            icon: Icon::Default,
            background: default_background(builtin::BACK).unwrap_or(PLUGIN_BACKGROUND).into(),
            size: Size::default(),
            settings: actions::default_settings(builtin::BACK),
            state: 0,
            double: None,
            long: None,
            pinned: false,
            resources: ActionSettings::new(),
        },
    );
    key.settings.insert("pageId".into(), page.id.to_string().into());
    profile.pages.push(page);
}

/// Restores the rules the rest of the code relies on, in case the file was edited by hand or
/// comes from version 0.1, where folder keys had no page. Returns true when something changed.
fn repair(profile: &mut Profile) -> bool {
    let before = profile.clone();
    if !profile.grid.is_valid() {
        profile.grid = Grid { columns: 5, rows: 3 };
    }

    for page in &mut profile.pages {
        for key in page.keys.values_mut() {
            if builtin::OLD_BACKGROUNDS.contains(&key.background.as_str()) {
                key.background = default_background(&key.action_id).unwrap_or(PLUGIN_BACKGROUND).into();
            }
        }
        let crowded: Vec<Position> = page
            .keys
            .iter()
            .filter(|(at, key)| {
                !key.size.is_valid() || page.keys.iter().any(|(other, neighbour)| other != *at && key.overlaps(**at, neighbour, *other))
            })
            .map(|(at, _)| *at)
            .collect();
        for position in crowded {
            page.keys.entry(position).and_modify(|key| key.size = Size::default());
        }
    }

    // Each folder page needs exactly one key opening it, on the page it says is its parent.
    let mut owned = HashSet::new();
    let mut missing = Vec::new();
    for page in &profile.pages {
        for (position, key) in page.keys.iter().filter(|(_, key)| key.action_id == builtin::FOLDER) {
            let target = folder_page(key).and_then(|id| profile.page(id));
            match target {
                Some(target) if target.parent_id == Some(page.id) && owned.insert(target.id) => {}
                _ => missing.push((page.id, *position)),
            }
        }
    }
    for page in &mut profile.pages {
        if page.parent_id.is_some() && !owned.contains(&page.id) {
            page.parent_id = None; // orphans become normal pages, nothing is lost
        }
    }
    for (page_id, position) in missing {
        let Some(mut key) = profile.page_mut(page_id).and_then(|page| page.keys.remove(&position)) else { continue };
        create_folder(profile, page_id, &mut key);
        if let Some(page) = profile.page_mut(page_id) {
            page.keys.insert(position, key);
        }
    }

    // Folders that only contain each other can be reached from nowhere.
    let mut reachable: HashSet<Uuid> = profile.root_pages().map(|page| page.id).collect();
    loop {
        let found: Vec<Uuid> = profile
            .pages
            .iter()
            .filter(|page| !reachable.contains(&page.id) && page.parent_id.is_some_and(|id| reachable.contains(&id)))
            .map(|page| page.id)
            .collect();
        if found.is_empty() {
            break;
        }
        reachable.extend(found);
    }
    profile.pages.retain(|page| reachable.contains(&page.id));
    if profile.root_pages().next().is_none() {
        profile.pages.push(Page::new("Page 1".into(), None));
    }
    *profile != before
}

fn default_settings() -> Settings {
    Settings {
        version: 1,
        profile_order: Vec::new(),
        active_profile_id: None,
        active_pages: Default::default(),
        server: ServerSettings {
            lan_enabled: false,
            port: DEFAULT_PORT,
            // 244 random bits from the system generator.
            token: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
        },
        deck: DeckSettings::default(),
        icon_folders: Vec::new(),
        keep_running: true,
        auto_profile: true,
        shows_frames: false,
    }
}

fn next_page_name(profile: &Profile) -> String {
    (profile.root_pages().count() + 1..)
        .map(|index| format!("Page {index}"))
        .find(|name| profile.pages.iter().all(|page| page.name != *name))
        .expect("the range is endless")
}

#[cfg(test)]
mod tests;
