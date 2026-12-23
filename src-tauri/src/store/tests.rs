use std::fs;

use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::{actions::builtin::*, model::KeyPatch};

fn open(folder: &TempDir) -> DeckStore {
    DeckStore::load(ConfigFiles::open(folder.path().into()).unwrap()).unwrap()
}

fn new_store() -> (TempDir, DeckStore) {
    let folder = tempfile::tempdir().unwrap();
    let store = open(&folder);
    (folder, store)
}

fn at(column: u8, row: u8) -> Position {
    Position { column, row }
}

/// Without the history, which is not saved.
fn saved(store: &DeckStore) -> DeckState {
    DeckState { revision: 0, can_undo: false, can_redo: false, can_paste: false, ..store.state() }
}

impl DeckStore {
    fn assign(&mut self, position: Position, action: &str) {
        let page_id = self.active_page_id();
        self.dispatch(Command::KeyAssign { page_id, position, action_id: action.into() }).unwrap();
    }

    fn shift(&mut self, from: Position, to: Position) {
        let page_id = self.active_page_id();
        self.dispatch(Command::KeyMove { page_id, from, to }).unwrap();
    }

    fn key_at(&self, position: Position) -> Option<&Key> {
        self.find_key(self.active_page_id(), position)
    }
}

#[test]
fn starts_with_a_5x3_profile() {
    let (_folder, store) = new_store();
    assert_eq!(store.active_profile().grid, Grid { columns: 5, rows: 3 });
    assert_eq!(store.active_profile().pages.len(), 1);
}

#[test]
fn moves_and_swaps_keys() {
    let (_folder, mut store) = new_store();
    store.assign(at(0, 0), RUN);
    store.assign(at(1, 0), OPEN_URL);
    let id = store.key_at(at(0, 0)).unwrap().id;
    store.shift(at(0, 0), at(1, 0));
    assert_eq!(store.key_at(at(1, 0)).unwrap().id, id);
    assert_eq!(store.key_at(at(0, 0)).unwrap().action_id, OPEN_URL);
    store.shift(at(1, 0), at(1, 0));
    store.shift(at(1, 0), at(4, 2));
    assert!(store.key_at(at(1, 0)).is_none());
    assert_eq!(store.key_at(at(4, 2)).unwrap().id, id);
}

#[test]
fn a_refused_command_changes_nothing() {
    let (_folder, mut store) = new_store();
    store.assign(at(4, 2), RUN);
    let page_id = store.active_page_id();
    store.dispatch(Command::GridResize { columns: Some(4), rows: Some(2) }).unwrap();
    let before = store.state();
    let refused = [
        Command::KeyAssign { page_id, position: at(4, 2), action_id: RUN.into() },
        Command::KeyAssign { page_id, position: at(0, 0), action_id: "nope".into() },
        Command::KeyMove { page_id, from: at(4, 2), to: at(4, 1) },
        Command::GridResize { columns: Some(0), rows: Some(2) },
        Command::PageDelete { page_id },
        Command::ProfileDelete { profile_id: before.profile.id },
        Command::ProfileCreate { name: "  ".into() },
        Command::KeyUpdate {
            page_id,
            position: at(4, 2),
            patch: KeyPatch { title: Some("x".into()), background: Some("red".into()), ..KeyPatch::default() },
        },
    ];
    for command in refused {
        assert!(store.dispatch(command.clone()).is_err(), "{command:?}");
        assert_eq!(store.state(), before, "{command:?}");
    }
    assert!(store.key_at(at(4, 2)).is_some(), "keys outside a smaller grid are kept");
}

#[test]
fn replacing_an_action_keeps_the_look_but_not_the_settings() {
    let (_folder, mut store) = new_store();
    store.assign(at(0, 0), RUN);
    let patch = KeyPatch {
        title: Some("OBS".into()),
        settings: json!({ "mode": "command", "command": "obs" }).as_object().cloned(),
        ..KeyPatch::default()
    };
    store.dispatch(Command::KeyUpdate { page_id: store.active_page_id(), position: at(0, 0), patch }).unwrap();
    store.assign(at(0, 0), OPEN_URL);
    let key = store.key_at(at(0, 0)).unwrap();
    assert_eq!((key.title.as_str(), key.background.as_str()), ("OBS", BONE));
    assert_eq!(key.settings, actions::default_settings(OPEN_URL));
}

#[test]
fn large_keys_never_overlap() {
    let (folder, mut store) = new_store();
    let page_id = store.active_page_id();
    let resize = |position, columns, rows| Command::KeyResize { page_id, position, columns, rows };
    store.assign(at(0, 0), RUN);
    store.assign(at(2, 0), OPEN_URL);
    store.assign(at(4, 2), KEYS);

    assert!(store.dispatch(resize(at(0, 0), 3, 1)).is_err(), "the neighbour is in the way");
    assert!(store.dispatch(resize(at(4, 2), 2, 1)).is_err(), "outside the grid");
    assert!(store.dispatch(resize(at(0, 0), 0, 1)).is_err());
    store.dispatch(resize(at(0, 0), 2, 2)).unwrap();
    let assign = Command::KeyAssign { page_id, position: at(1, 1), action_id: RUN.into() };
    assert!(store.dispatch(assign).is_err(), "covered by the large key");

    // Swapping needs room for both.
    assert!(store.dispatch(Command::KeyMove { page_id, from: at(4, 2), to: at(1, 1) }).is_err());
    store.shift(at(0, 0), at(3, 0));
    assert!(store.key_at(at(3, 0)).is_some_and(|key| key.action_id == RUN), "slides over free cells");
    store.dispatch(Command::KeyDelete { page_id, position: at(4, 2) }).unwrap();
    store.shift(at(3, 0), at(4, 2));
    assert!(store.key_at(at(3, 1)).is_some_and(|key| key.action_id == RUN), "slides back inside the grid");
    assert!(store.dispatch(Command::KeyMove { page_id, from: at(2, 0), to: at(3, 1) }).is_err(), "they would still overlap");
    store.shift(at(2, 0), at(0, 0));
    store.shift(at(3, 1), at(0, 0));
    assert!(store.key_at(at(0, 0)).is_some_and(|key| key.action_id == RUN), "swaps when both have room");
    assert!(store.key_at(at(3, 1)).is_some_and(|key| key.action_id == OPEN_URL));

    store.flush().unwrap();
    assert_eq!(saved(&open(&folder)), saved(&store));
}

#[test]
fn repairs_overlaps_and_old_colours() {
    let (folder, mut store) = new_store();
    store.assign(at(0, 0), RUN);
    store.assign(at(1, 0), DISCORD_MUTE);
    store.flush().unwrap();
    let path = folder.path().join("profiles").join(format!("{}.json", store.active_profile().id));
    let mut saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let keys = &mut saved["pages"][0]["keys"];
    keys["0,0"]["size"] = json!({ "columns": 2, "rows": 1 });
    keys["0,0"]["background"] = json!("#123456");
    keys["1,0"]["background"] = json!("#2f3352");
    fs::write(&path, saved.to_string()).unwrap();

    let store = open(&folder);
    let (first, second) = (store.key_at(at(0, 0)).unwrap(), store.key_at(at(1, 0)).unwrap());
    assert_eq!((first.size, first.background.as_str()), (Size::default(), "#123456"));
    assert_eq!(second.background, GRAPHITE);
}

#[test]
fn folders_live_and_die_with_their_key() {
    let (_folder, mut store) = new_store();
    let root = store.active_page_id();
    store.assign(at(0, 0), FOLDER);
    let folder = folder_page(store.key_at(at(0, 0)).unwrap()).unwrap();

    store.dispatch(Command::PageActivate { page_id: folder }).unwrap();
    assert_eq!(store.key_at(at(0, 0)).unwrap().action_id, BACK);
    assert!(store.dispatch(Command::PageDelete { page_id: folder }).is_err());
    store.assign(at(1, 0), FOLDER);
    let nested = folder_page(store.key_at(at(1, 0)).unwrap()).unwrap();
    store.dispatch(Command::PageActivate { page_id: nested }).unwrap();

    store.dispatch(Command::KeyDelete { page_id: root, position: at(0, 0) }).unwrap();
    assert_eq!(store.active_profile().pages.len(), 1);
    assert_eq!(store.active_page_id(), root);
}

#[test]
fn folder_keys_from_version_0_1_get_a_page() {
    let (folder, mut store) = new_store();
    store.assign(at(2, 1), FOLDER);
    store.flush().unwrap();
    // Version 0.1: no `parentId`, no settings, no page behind the key.
    let path = folder.path().join("profiles").join(format!("{}.json", store.active_profile().id));
    let mut saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    saved["pages"].as_array_mut().unwrap().truncate(1);
    saved["pages"][0].as_object_mut().unwrap().remove("parentId");
    saved["pages"][0]["keys"]["2,1"]["settings"] = json!({});
    fs::write(&path, saved.to_string()).unwrap();

    let store = open(&folder);
    let target = folder_page(store.key_at(at(2, 1)).unwrap()).unwrap();
    assert_eq!(store.active_profile().page(target).unwrap().parent_id, Some(store.active_page_id()));
    assert_eq!(store.active_profile().root_pages().count(), 1);
}

#[test]
fn quick_grid_changes_add_up() {
    let (_folder, mut store) = new_store();
    store.dispatch(Command::GridResize { columns: Some(8), rows: None }).unwrap();
    store.dispatch(Command::GridResize { columns: None, rows: Some(4) }).unwrap();
    assert_eq!(store.active_profile().grid, Grid { columns: 8, rows: 4 });
}

#[test]
fn deleting_the_shown_page_shows_its_neighbour() {
    let (_folder, mut store) = new_store();
    let first = store.active_page_id();
    store.dispatch(Command::PageCreate).unwrap();
    assert_ne!(store.active_page_id(), first);
    store.dispatch(Command::PageDelete { page_id: store.active_page_id() }).unwrap();
    assert_eq!(store.active_page_id(), first);
}

#[test]
fn restores_everything_after_a_restart() {
    let (folder, mut store) = new_store();
    store.assign(at(2, 1), FOLDER);
    store.dispatch(Command::ProfileCreate { name: "Jeux".into() }).unwrap();
    store.dispatch(Command::GridResize { columns: Some(8), rows: Some(4) }).unwrap();
    store.dispatch(Command::PageCreate).unwrap();
    store.flush().unwrap();
    assert_eq!(saved(&open(&folder)), saved(&store));

    store.dispatch(Command::ProfileDelete { profile_id: store.active_profile().id }).unwrap();
    store.flush().unwrap();
    assert_eq!(fs::read_dir(folder.path().join("profiles")).unwrap().count(), 1);
    assert_eq!(saved(&open(&folder)), saved(&store));
}

#[test]
fn sets_a_corrupted_profile_aside() {
    let (folder, mut store) = new_store();
    store.flush().unwrap();
    let profiles = folder.path().join("profiles");
    fs::write(profiles.join(format!("{}.json", store.active_profile().id)), "{ broken").unwrap();
    open(&folder).flush().unwrap();
    let backup = fs::read_dir(&profiles)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains(".invalid-"));
    assert_eq!(fs::read_to_string(backup.unwrap()).unwrap(), "{ broken");
}

#[test]
fn keeps_changes_while_the_disk_refuses_them() {
    let (folder, mut store) = new_store();
    store.flush().unwrap();
    let (profiles, away) = (folder.path().join("profiles"), folder.path().join("away"));
    fs::rename(&profiles, &away).unwrap();
    store.dispatch(Command::GridResize { columns: Some(8), rows: Some(4) }).unwrap();
    assert!(store.flush().is_err());
    fs::rename(&away, &profiles).unwrap();
    store.flush().unwrap();
    assert_eq!(saved(&open(&folder)), saved(&store));
    assert_eq!(fs::read_dir(&profiles).unwrap().count(), 1, "no temporary file left");
}

#[test]
fn accepts_only_real_images() {
    let (folder, store) = new_store();
    let path = folder.path().join("fake.png");
    fs::write(&path, "not an image").unwrap();
    assert!(store.files().import_image(&path).is_err());
    fs::write(&path, "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    let Icon::Image { file, style } = store.files().import_image(&path).unwrap() else { panic!("not an image") };
    assert_eq!(style, crate::model::ImageStyle::Tile);
    assert_eq!(store.files().read_image(&file).unwrap().1, "image/svg+xml");
    assert!(store.files().read_image("../settings.json").is_none());
}

#[test]
fn undoes_and_redoes() {
    let (folder, mut store) = new_store();
    let page_id = store.active_page_id();
    let empty = saved(&store);
    assert!(store.dispatch(Command::Undo).is_err());
    store.assign(at(0, 0), RUN);
    let title = |text: &str| Command::KeyUpdate {
        page_id,
        position: at(0, 0),
        patch: KeyPatch { title: Some(text.into()), ..KeyPatch::default() },
    };
    for text in ["J", "Je", "Jeu"] {
        store.dispatch(title(text)).unwrap();
    }
    store.dispatch(Command::PageCreate).unwrap();
    let full = saved(&store);

    store.dispatch(Command::Undo).unwrap();
    assert_eq!((store.active_page_id(), store.active_profile().pages.len()), (page_id, 1), "back to the page of the change");
    store.dispatch(Command::Undo).unwrap();
    assert_eq!(store.key_at(at(0, 0)).unwrap().title, "", "a word typed at once is one change");
    store.dispatch(Command::Undo).unwrap();
    assert_eq!(saved(&store), empty);
    assert!(!store.state().can_undo && store.state().can_redo);
    for _ in 0..3 {
        store.dispatch(Command::Redo).unwrap();
    }
    assert_eq!(saved(&store), full);

    // A deleted profile comes back, on the disk too.
    store.dispatch(Command::ProfileCreate { name: "Jeux".into() }).unwrap();
    store.flush().unwrap();
    store.dispatch(Command::ProfileDelete { profile_id: store.active_profile().id }).unwrap();
    store.flush().unwrap();
    store.dispatch(Command::Undo).unwrap();
    store.flush().unwrap();
    assert_eq!(open(&folder).state().profiles.len(), 2);
}

#[test]
fn copies_folders_to_another_profile() {
    let (_folder, mut store) = new_store();
    store.assign(at(0, 0), FOLDER);
    let inside = folder_page(store.key_at(at(0, 0)).unwrap()).unwrap();
    store.dispatch(Command::KeyAssign { page_id: inside, position: at(1, 0), action_id: FOLDER.into() }).unwrap();
    store.dispatch(Command::KeyCopy { page_id: store.active_page_id(), position: at(0, 0) }).unwrap();
    store.dispatch(Command::ProfileCreate { name: "Copie".into() }).unwrap();
    let page_id = store.active_page_id();
    store.dispatch(Command::KeyPaste { page_id, position: at(2, 1) }).unwrap();

    let pages = &store.active_profile().pages;
    assert_eq!(pages.len(), 3, "the page, the folder, and the folder inside");
    let copy = store.active_profile().page(folder_page(store.key_at(at(2, 1)).unwrap()).unwrap()).unwrap();
    assert!(copy.id != inside && copy.parent_id == Some(page_id));
    let nested = folder_page(&copy.keys[&at(1, 0)]).unwrap();
    assert_eq!(store.active_profile().page(nested).unwrap().parent_id, Some(copy.id));
    let mut profile = store.active_profile().clone();
    assert!(!repair(&mut profile), "nothing to repair");
}

#[test]
fn pinned_keys_are_on_every_page() {
    let (_folder, mut store) = new_store();
    let first = store.active_page_id();
    store.assign(at(0, 0), DISCORD_MUTE);
    let id = store.key_at(at(0, 0)).unwrap().id;
    store.dispatch(Command::PageCreate).unwrap();
    let second = store.active_page_id();
    assert!(store.key_at(at(0, 0)).is_none());
    store.dispatch(Command::KeyPin { page_id: first, position: at(0, 0), pinned: true }).unwrap();
    assert_eq!(store.key_at(at(0, 0)).unwrap().id, id);

    // Changed from the page where it is only shown.
    store.shift(at(0, 0), at(1, 1));
    assert_eq!(store.active_profile().page(first).unwrap().keys[&at(1, 1)].id, id);
    store.dispatch(Command::KeyAssign { page_id: second, position: at(2, 1), action_id: RUN.into() }).unwrap();
    store.shift(at(1, 1), at(2, 1));
    assert_eq!(store.key_at(at(2, 1)).unwrap().action_id, RUN, "a key of the page itself comes first");

    store.dispatch(Command::KeyDelete { page_id: second, position: at(2, 1) }).unwrap();
    store.dispatch(Command::PageDelete { page_id: first }).unwrap();
    assert_eq!(store.active_profile().page(second).unwrap().keys[&at(2, 1)].id, id, "it moves when its page goes away");
}

#[test]
fn profiles_added_by_hand_come_last_by_name() {
    let (folder, mut store) = new_store();
    let model = store.active_profile().clone();
    store.flush().unwrap();
    for name in ["Vidéo", "accueil", "Jeux"] {
        let profile = Profile { id: Uuid::new_v4(), name: name.into(), ..model.clone() };
        let path = folder.path().join("profiles").join(format!("{}.json", profile.id));
        fs::write(path, serde_json::to_string(&profile).unwrap()).unwrap();
    }
    let names: Vec<_> = open(&folder).state().profiles.into_iter().map(|profile| profile.name).collect();
    assert_eq!(names, ["Par défaut", "accueil", "Jeux", "Vidéo"]);
}
