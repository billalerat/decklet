//! Several actions on one key.

use std::time::Duration;

use serde::Deserialize;
use uuid::Uuid;

use super::{ActionResult, builtin, execute, with_action};
use crate::{
    core::Core,
    model::{ActionSettings, Key},
};

const MAX_STEPS: usize = 60;
const MAX_WAIT: u64 = 60_000;

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Settings {
    mode: Mode,
    steps: Vec<Step>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Mode {
    /// All of them, one after the other.
    #[default]
    Sequence,
    /// The next one at each press.
    Alternate,
    Random,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    action_id: String,
    #[serde(default)]
    settings: ActionSettings,
    /// Milliseconds before the next step.
    #[serde(default = "short")]
    wait: u64,
}

fn short() -> u64 {
    100
}

pub async fn run(core: &Core, key: &Key, settings: Settings) -> ActionResult {
    let count = settings.steps.len();
    if count == 0 {
        return Err("Ajoute au moins une action.".into());
    }
    if count > MAX_STEPS {
        return Err(format!("Trop d’actions ({MAX_STEPS} au maximum)."));
    }
    match settings.mode {
        Mode::Sequence => {
            // Two sequences at once would mix the keys they type.
            let _turn = core.sequence().await;
            for (index, step) in settings.steps.iter().enumerate() {
                run_step(core, key, step).await.map_err(|error| format!("Action {} : {error}", index + 1))?;
                if index + 1 < count {
                    tokio::time::sleep(Duration::from_millis(step.wait.min(MAX_WAIT))).await;
                }
            }
            Ok(if count == 1 { "1 action faite.".into() } else { format!("{count} actions faites.") })
        }
        Mode::Alternate => {
            let index = key.state % count;
            let result = run_step(core, key, &settings.steps[index]).await?;
            core.edit_key(key.id, |key| key.state = (index + 1) % count);
            Ok(result)
        }
        Mode::Random => run_step(core, key, &settings.steps[Uuid::new_v4().as_u128() as usize % count]).await,
    }
}

async fn run_step(core: &Core, key: &Key, step: &Step) -> ActionResult {
    if !builtin::can_be_a_step(&step.action_id) {
        return Err("cette action demande une touche à elle.".into());
    }
    let key = with_action(key.clone(), step.action_id.clone(), step.settings.clone());
    // Boxed: a step runs the same function as a key.
    Box::pin(execute(core, &key)).await
}
