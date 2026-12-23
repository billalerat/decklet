//! From fingers to actions: a press, a second one right after, or one that lasts.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use uuid::Uuid;

use crate::{
    actions::{self, builtin},
    core::Core,
    model::{Event, Key, KeyAction, Position},
};

/// A press that lasts longer than this is a long one.
const LONG: Duration = Duration::from_millis(420);
/// Time left to press a second time.
const DOUBLE: Duration = Duration::from_millis(260);
/// How long a plugin sees its key held, when the press is decided after the finger left.
const TAP: Duration = Duration::from_millis(60);

type Place = (Uuid, Position);

#[derive(Default)]
pub struct Presses {
    phases: Mutex<HashMap<Place, Phase>>,
    count: AtomicU64,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Down(u64),
    /// Released: a second press may follow.
    Waiting(u64),
    /// The action is done, the finger is still there.
    Done,
}

impl Presses {
    fn lock(&self) -> MutexGuard<'_, HashMap<Place, Phase>> {
        self.phases.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next(&self) -> u64 {
        self.count.fetch_add(1, Ordering::Relaxed)
    }

    /// Moves on only if nothing else happened to this key meanwhile.
    fn replace(&self, place: Place, from: Phase, to: Option<Phase>) -> bool {
        let mut phases = self.lock();
        if phases.get(&place) != Some(&from) {
            return false;
        }
        match to {
            Some(phase) => phases.insert(place, phase),
            None => phases.remove(&place),
        };
        true
    }
}

/// The action of a long press: the one the user chose, or the one that goes with the key.
fn long_action(key: &Key) -> Option<KeyAction> {
    key.long.clone().or_else(|| {
        (key.action_id == builtin::TIMER).then(|| KeyAction { action_id: builtin::TIMER_RESET.into(), settings: Default::default() })
    })
}

/// Most keys act at once. Only those with other gestures have to wait and see.
fn has_gestures(key: &Key) -> bool {
    key.double.is_some() || long_action(key).is_some()
}

impl Core {
    pub(crate) fn key_down(self: &Arc<Self>, page_id: Uuid, position: Position) {
        let Some(key) = self.find_key(page_id, position) else { return };
        let is_plugin = self.is_plugin_action(&key.action_id);
        if !has_gestures(&key) {
            self.emit(Event::KeyDown { page_id, position });
            if !is_plugin {
                self.run_later(page_id, position); // the plugin host listens to the same events
            }
            return;
        }
        // A plugin must not hear of a press that may turn into something else.
        if !is_plugin {
            self.emit(Event::KeyDown { page_id, position });
        }
        let place = (page_id, position);
        let is_second = matches!(self.presses().lock().get(&place), Some(Phase::Waiting(_)));
        if is_second && let Some(action) = key.double.clone() {
            self.presses().lock().insert(place, Phase::Done);
            self.run_gesture(key, action);
            return;
        }
        let phase = Phase::Down(self.presses().next());
        self.presses().lock().insert(place, phase);
        if let Some(action) = long_action(&key) {
            let core = Arc::clone(self);
            tokio::spawn(async move {
                tokio::time::sleep(LONG).await;
                if core.presses().replace(place, phase, Some(Phase::Done)) {
                    core.run_gesture(key, action);
                }
            });
        }
    }

    pub(crate) fn key_up(self: &Arc<Self>, page_id: Uuid, position: Position) {
        let place = (page_id, position);
        let phase = self.presses().lock().get(&place).copied();
        let Some(phase) = phase else {
            return self.emit(Event::KeyUp { page_id, position });
        };
        let key = self.find_key(page_id, position);
        let is_plugin = key.as_ref().is_some_and(|key| self.is_plugin_action(&key.action_id));
        if !is_plugin {
            self.emit(Event::KeyUp { page_id, position });
        }
        if !matches!(phase, Phase::Down(_)) {
            if phase == Phase::Done {
                self.presses().lock().remove(&place);
            }
            return;
        }
        if key.is_some_and(|key| key.double.is_some()) {
            let waiting = Phase::Waiting(self.presses().next());
            self.presses().lock().insert(place, waiting);
            let core = Arc::clone(self);
            tokio::spawn(async move {
                tokio::time::sleep(DOUBLE).await;
                if core.presses().replace(place, waiting, None) {
                    core.run_single(page_id, position, is_plugin);
                }
            });
        } else {
            self.presses().lock().remove(&place);
            self.run_single(page_id, position, is_plugin);
        }
    }

    fn run_single(self: &Arc<Self>, page_id: Uuid, position: Position, is_plugin: bool) {
        if !is_plugin {
            return self.run_later(page_id, position);
        }
        let core = Arc::clone(self);
        tokio::spawn(async move {
            core.emit(Event::KeyDown { page_id, position });
            tokio::time::sleep(TAP).await;
            core.emit(Event::KeyUp { page_id, position });
        });
    }

    fn run_later(self: &Arc<Self>, page_id: Uuid, position: Position) {
        let core = Arc::clone(self);
        // The result is already reported to the user by `run_key`.
        tokio::spawn(async move { core.run_key(page_id, position).await.map(drop) });
    }

    fn run_gesture(self: &Arc<Self>, key: Key, action: KeyAction) {
        let core = Arc::clone(self);
        tokio::spawn(async move {
            // The key lends its id and its lamp to the action.
            let key = actions::with_action(key, action.action_id, action.settings);
            core.run(&key).await.map(drop)
        });
    }
}
