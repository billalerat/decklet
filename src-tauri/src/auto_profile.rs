//! Shows the profile of the program being used, and comes back after it.

use std::{sync::Arc, time::Duration};

use uuid::Uuid;

use crate::{
    core::Core,
    model::{AppRule, Command},
};

const LOOK_EVERY: Duration = Duration::from_millis(450);

#[derive(Default)]
struct Follower {
    /// What the programs asked for at the last two looks: a window that only passes by changes nothing.
    seen: Option<Uuid>,
    settled: Option<Uuid>,
    /// Shown before the first automatic change.
    before: Option<Uuid>,
}

impl Follower {
    /// The profile to show now, if it must change.
    ///
    /// Only a change of program counts. The user can pick another profile during a game, and keep it.
    fn follow(&mut self, wanted: Option<Uuid>, current: Uuid) -> Option<Uuid> {
        if std::mem::replace(&mut self.seen, wanted) != wanted || self.settled == wanted {
            return None;
        }
        let previous = std::mem::replace(&mut self.settled, wanted);
        match wanted {
            Some(profile) => {
                self.before.get_or_insert(current);
                (profile != current).then_some(profile)
            }
            None => {
                let before = self.before.take()?;
                (previous == Some(current) && before != current).then_some(before)
            }
        }
    }
}

/// The program in front wins, then those that only have to be open.
fn wanted(rules: &[(Uuid, Vec<AppRule>)], front: &str, open: &[String]) -> Option<Uuid> {
    let find = |is_match: &dyn Fn(&AppRule) -> bool| rules.iter().find(|(_, apps)| apps.iter().any(is_match)).map(|(id, _)| *id);
    find(&|rule| rule.app.eq_ignore_ascii_case(front))
        .or_else(|| find(&|rule| rule.while_open && open.iter().any(|app| rule.app.eq_ignore_ascii_case(app))))
}

pub async fn watch(core: Arc<Core>) {
    let mut follower = Follower::default();
    let mut timer = tokio::time::interval(LOOK_EVERY);
    loop {
        timer.tick().await;
        let rules = core.app_rules();
        if rules.is_empty() {
            follower = Follower::default();
            continue;
        }
        let needs_open = rules.iter().any(|(_, apps)| apps.iter().any(|rule| rule.while_open));
        // Nothing in front that counts, or Decklet itself: the user is editing, everything stays.
        let Some((front, open)) = core.pc().programs(needs_open).await else { continue };
        let current = core.active_profile_id();
        if let Some(profile_id) = follower.follow(wanted(&rules, &front, &open), current)
            && let Err(error) = core.dispatch(Command::ProfileActivate { profile_id })
        {
            log::warn!("profile not shown: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_programs_but_not_against_the_user() {
        let [home, game, music] = [Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3)];
        let mut follower = Follower::default();
        assert_eq!(follower.follow(None, home), None);
        assert_eq!(follower.follow(Some(game), home), None, "maybe only passing by");
        assert_eq!(follower.follow(Some(game), home), Some(game));
        assert_eq!(follower.follow(Some(game), music), None, "the user chose something else during the game");
        assert_eq!(follower.follow(None, music), None);
        assert_eq!(follower.follow(None, music), None, "and keeps it after the game");

        follower.follow(Some(game), music);
        assert_eq!(follower.follow(Some(game), music), Some(game));
        follower.follow(None, game);
        assert_eq!(follower.follow(None, game), Some(music), "back to what was there before");
    }

    #[test]
    fn the_program_in_front_wins() {
        let rule = |app: &str, while_open| AppRule { app: app.into(), name: String::new(), while_open };
        let [game, video] = [Uuid::from_u128(1), Uuid::from_u128(2)];
        let rules = [(game, vec![rule("Game.exe", true)]), (video, vec![rule("player.exe", false)])];
        let open = ["GAME.EXE".to_owned(), "player.exe".to_owned()];
        assert_eq!(wanted(&rules, "Player.exe", &open), Some(video));
        assert_eq!(wanted(&rules, "discord.exe", &open), Some(game), "still open behind");
        assert_eq!(wanted(&rules, "discord.exe", &open[1..]), None);
    }
}
