//! Undoing, redoing, copying and pasting.

use std::{
    collections::{BTreeMap, HashMap},
    time::{Duration, Instant},
};

use uuid::Uuid;

use super::{CommandResult, DeckStore, covering, folder_page};
use crate::{
    actions::builtin,
    model::{Command, Key, Page, Position, Profile, Size},
};

const MAX_STEPS: usize = 60;
/// Letters typed one after the other are one change.
const SAME_CHANGE: Duration = Duration::from_millis(1500);

#[derive(Clone, PartialEq)]
struct Snapshot {
    profiles: HashMap<Uuid, Profile>,
    order: Vec<Uuid>,
    active_profile: Option<Uuid>,
    active_pages: BTreeMap<Uuid, Uuid>,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last: Option<(String, Instant)>,
    pub(super) revision: u32,
}

/// A copied key, with the pages of its folder.
#[derive(Clone)]
pub struct Clip {
    pub key: Key,
    pub pages: Vec<Page>,
}

/// None for the commands that only change what is shown.
fn describe(command: &Command) -> Option<String> {
    Some(match command {
        Command::PageActivate { .. } | Command::ProfileActivate { .. } | Command::KeyCopy { .. } | Command::Undo | Command::Redo => {
            return None;
        }
        // These come once per letter, or per step of a colour picker.
        Command::KeyUpdate { page_id, position, patch } => {
            let part = (patch.title.is_some(), patch.icon.is_some(), patch.background.is_some(), patch.settings.is_some());
            format!("key {page_id} {position} {part:?}")
        }
        Command::KeySetGesture { page_id, position, gesture, action: Some(action) } => {
            format!("gesture {page_id} {position} {gesture:?} {}", action.action_id)
        }
        Command::PageRename { page_id, .. } => format!("page {page_id}"),
        _ => String::new(),
    })
}

impl DeckStore {
    /// To call before a change. `keep` records it once the change succeeded.
    pub(super) fn prepare(&self, command: &Command) -> Option<Before> {
        let what = describe(command)?;
        let is_same = !what.is_empty() && self.history.last.as_ref().is_some_and(|(last, at)| *last == what && at.elapsed() < SAME_CHANGE);
        Some(Before { what, snapshot: (!is_same).then(|| self.snapshot()) })
    }

    pub(super) fn keep(&mut self, before: Option<Before>) {
        let Some(Before { what, snapshot }) = before else { return };
        self.history.last = Some((what, Instant::now()));
        if let Some(snapshot) = snapshot {
            self.history.undo.push(snapshot);
            let extra = self.history.undo.len().saturating_sub(MAX_STEPS);
            self.history.undo.drain(..extra);
        }
        self.history.redo.clear();
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    pub(super) fn undo(&mut self) -> CommandResult {
        let snapshot = self.history.undo.pop().ok_or("Rien à annuler.")?;
        let now = self.snapshot();
        self.history.redo.push(now);
        self.restore(snapshot);
        Ok(())
    }

    pub(super) fn redo(&mut self) -> CommandResult {
        let snapshot = self.history.redo.pop().ok_or("Rien à rétablir.")?;
        let now = self.snapshot();
        self.history.undo.push(now);
        self.restore(snapshot);
        Ok(())
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            profiles: self.profiles.clone(),
            order: self.settings.profile_order.clone(),
            active_profile: self.settings.active_profile_id,
            active_pages: self.settings.active_pages.clone(),
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.history.last = None;
        self.history.revision += 1;
        for (id, profile) in &snapshot.profiles {
            if self.profiles.get(id) != Some(profile) {
                self.dirty_profiles.insert(*id);
                self.deleted_profiles.remove(id);
            }
        }
        for id in self.profiles.keys().filter(|id| !snapshot.profiles.contains_key(id)) {
            self.dirty_profiles.remove(id);
            self.deleted_profiles.insert(*id);
        }
        self.profiles = snapshot.profiles;
        self.settings.profile_order = snapshot.order;
        self.settings.active_profile_id = snapshot.active_profile;
        self.settings.active_pages = snapshot.active_pages;
        self.settings_dirty = true;
    }

    pub(super) fn copy_key(&mut self, page_id: Uuid, position: Position) -> CommandResult {
        let profile = self.active_profile();
        let key = self.find_key(page_id, position).ok_or("Cette case est vide.")?.clone();
        // The folder behind the key, and the folders inside it.
        let mut pages: Vec<Page> = folder_page(&key).and_then(|id| profile.page(id)).cloned().into_iter().collect();
        let mut index = 0;
        while let Some(parent) = pages.get(index).map(|page| page.id) {
            pages.extend(profile.pages.iter().filter(|page| page.parent_id == Some(parent)).cloned());
            index += 1;
        }
        self.clip = Some(Clip { key: Key { pinned: false, ..key }, pages });
        Ok(())
    }

    pub(super) fn paste_key(&mut self, page_id: Uuid, position: Position) -> CommandResult {
        let clip = self.clip.clone().ok_or("Copie d’abord une touche.")?;
        self.place_clip(clip, page_id, position)
    }

    /// Puts a key and its folder on a page, with ids of their own.
    pub fn place_clip(&mut self, clip: Clip, page_id: Uuid, position: Position) -> CommandResult {
        self.require_inside_grid(position)?;
        let grid = self.active_profile().grid;
        let page = self.active_profile().page(page_id).ok_or("Page introuvable.")?;
        if covering(page, position).is_some_and(|at| at != position) {
            return Err("Une touche plus grande occupe cette case.".into());
        }
        let Clip { mut key, mut pages } = clip;
        if key.action_id == builtin::FOLDER && pages.is_empty() {
            return Err("Ce dossier n’existe plus.".into());
        }
        let has_room = key.fits(position, grid) && page.keys.iter().all(|(at, other)| *at == position || !key.overlaps(position, other, *at));
        if !has_room {
            key.size = Size::default();
        }
        if let Some(previous) = self.edit_page(page_id)?.keys.remove(&position) {
            self.delete_folder_of(&previous);
        }

        let new_ids: HashMap<Uuid, Uuid> = pages.iter().map(|page| (page.id, Uuid::new_v4())).collect();
        let renew = |key: &mut Key| {
            key.id = Uuid::new_v4();
            if let Some(id) = folder_page(key).and_then(|old| new_ids.get(&old)) {
                key.settings.insert("pageId".into(), id.to_string().into());
            }
        };
        renew(&mut key);
        for page in &mut pages {
            page.id = new_ids[&page.id];
            page.parent_id = Some(page.parent_id.and_then(|parent| new_ids.get(&parent).copied()).unwrap_or(page_id));
            page.keys.values_mut().for_each(renew);
        }
        self.edit_profile().pages.extend(pages);
        self.edit_page(page_id)?.keys.insert(position, key);
        Ok(())
    }
}

pub(super) struct Before {
    what: String,
    /// None when this goes on with the change before it.
    snapshot: Option<Snapshot>,
}
