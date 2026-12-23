//! Timers and stopwatches. They keep going when another page or profile is shown.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use serde::Deserialize;
use tokio::sync::{Notify, broadcast::error::RecvError};
use uuid::Uuid;

use crate::{
    actions::{ActionResult, builtin},
    core::Core,
    model::{ActionSettings, Display, Event, Key, TimerPhase, Widget},
};

const TICK: Duration = Duration::from_millis(200);
const CHIME_EVERY: Duration = Duration::from_secs(3);
/// Nobody is there: no need to insist.
const RINGS_FOR: Duration = Duration::from_secs(45);
const MAX_SECONDS: u64 = 24 * 3600;

#[derive(Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    #[default]
    Timer,
    Stopwatch,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
struct Settings {
    kind: Kind,
    seconds: u64,
    sound: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { kind: Kind::Timer, seconds: 300, sound: true }
    }
}

impl Settings {
    fn read(settings: &ActionSettings) -> Self {
        serde_json::from_value(settings.clone().into()).unwrap_or_default()
    }

    fn total(&self) -> Duration {
        Duration::from_secs(self.seconds.clamp(1, MAX_SECONDS))
    }
}

/// A timer that was started. The others are not kept.
#[derive(Clone, Copy, Default)]
struct Run {
    /// Time already counted before the last start.
    before: Duration,
    since: Option<Instant>,
    ringing: Option<Instant>,
    last_chime: Option<Instant>,
}

impl Run {
    fn elapsed(&self) -> Duration {
        self.before + self.since.map_or(Duration::ZERO, |since| since.elapsed())
    }
}

#[derive(Default)]
pub struct Timers {
    runs: Mutex<HashMap<Uuid, Run>>,
    changed: Notify,
}

impl Timers {
    fn lock(&self) -> MutexGuard<'_, HashMap<Uuid, Run>> {
        self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts, pauses, goes on, or stops the ringing.
    pub fn press(&self, key: &Key) -> ActionResult {
        let settings = Settings::read(&key.settings);
        let mut runs = self.lock();
        let run = runs.entry(key.id).or_default();
        let message = if run.ringing.is_some() {
            runs.remove(&key.id);
            "Minuteur arrêté."
        } else if run.since.is_some() {
            *run = Run { before: run.elapsed(), ..Run::default() };
            "En pause."
        } else {
            run.since = Some(Instant::now());
            if settings.kind == Kind::Timer { "Minuteur lancé." } else { "Chronomètre lancé." }
        };
        drop(runs);
        self.changed.notify_one();
        Ok(message.into())
    }

    pub fn reset(&self, key_id: Uuid) -> ActionResult {
        self.lock().remove(&key_id);
        self.changed.notify_one();
        Ok("Remis à zéro.".into())
    }

    fn display(&self, key: &Key) -> Display {
        let settings = Settings::read(&key.settings);
        let run = self.lock().get(&key.id).copied();
        let (elapsed, total) = (run.map_or(Duration::ZERO, |run| run.elapsed()), settings.total());
        let phase = match run {
            None => TimerPhase::Idle,
            Some(Run { ringing: Some(_), .. }) => TimerPhase::Ringing,
            Some(Run { since: Some(_), .. }) => TimerPhase::Running,
            Some(_) => TimerPhase::Paused,
        };
        let (seconds, progress) = match settings.kind {
            Kind::Stopwatch => (elapsed.as_secs(), 0.0),
            Kind::Timer => {
                let left = total.saturating_sub(elapsed);
                // Rounded up: "0:01" until the very end, and "5:00" at the start.
                (left.as_secs_f64().ceil() as u64, left.as_secs_f32() / total.as_secs_f32())
            }
        };
        Display {
            key_id: key.id,
            widget: Some(Widget::Timer { text: format(seconds), progress: (progress * 200.0).round() / 200.0, phase }),
            ..Display::default()
        }
    }
}

fn format(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

pub fn start(core: &Arc<Core>) {
    let own = Arc::clone(core);
    let mut events = core.subscribe();
    tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(Event::State { .. }) | Err(RecvError::Lagged(_)) => own.timers().changed.notify_one(),
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
    let core = Arc::clone(core);
    tokio::spawn(async move {
        loop {
            let is_running = tick(&core);
            let keys = core.keys(|key| key.action_id == builtin::TIMER);
            core.show(keys.iter().map(|key| core.timers().display(key)).collect());
            let changed = core.timers().changed.notified();
            if is_running {
                let _ = tokio::time::timeout(TICK, changed).await;
            } else {
                changed.await;
            }
        }
    });
}

/// Rings what is over. Returns false when nothing moves any more.
fn tick(core: &Core) -> bool {
    let ids: Vec<Uuid> = core.timers().lock().keys().copied().collect();
    let settings: HashMap<Uuid, Settings> =
        ids.iter().filter_map(|id| Some((*id, core.key(*id)?))).map(|(id, key)| (id, Settings::read(&key.settings))).collect();
    let mut must_chime = false;
    let mut runs = core.timers().lock();
    // A deleted key takes its timer with it.
    runs.retain(|id, _| settings.contains_key(id));
    runs.retain(|_, run| run.ringing.is_none_or(|since| since.elapsed() < RINGS_FOR));
    for (id, run) in runs.iter_mut() {
        let settings = settings[id];
        if settings.kind == Kind::Timer && run.ringing.is_none() && run.since.is_some() && run.elapsed() >= settings.total() {
            run.ringing = Some(Instant::now());
        }
        if run.ringing.is_some() && settings.sound && run.last_chime.is_none_or(|last| last.elapsed() >= CHIME_EVERY) {
            run.last_chime = Some(Instant::now());
            must_chime = true;
        }
    }
    let is_running = runs.values().any(|run| run.since.is_some());
    drop(runs);
    if must_chime {
        core.pc().chime();
    }
    is_running
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_durations() {
        assert_eq!([0, 5, 65, 3600, 3725].map(format), ["0:00", "0:05", "1:05", "1:00:00", "1:02:05"]);
    }
}
