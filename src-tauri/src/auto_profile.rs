//! Shows the profile of the program being used, and comes back after it.

use std::{sync::Arc, time::Duration};

use uuid::Uuid;

use crate::{
    core::Core,
    model::{AppRule, Command},
};

const LOOK_EVERY: Duration = Duration::from_millis(450);

/// What a program asks for: a profile, and maybe one of its pages.
type Place = (Uuid, Option<Uuid>);

#[derive(Default)]
struct Follower {
    /// What the programs asked for at the last two looks: a window that only passes by changes nothing.
    seen: Option<Place>,
    settled: Option<Place>,
    /// Shown before the first automatic change.
    before: Option<Uuid>,
}

impl Follower {
    /// What to show now, if it must change.
    ///
    /// Only a change of program counts. The user can pick another profile during a game, and keep it.
    fn follow(&mut self, wanted: Option<Place>, current: Uuid) -> Option<Place> {
        if std::mem::replace(&mut self.seen, wanted) != wanted || self.settled == wanted {
            return None;
        }
        let previous = std::mem::replace(&mut self.settled, wanted);
        match wanted {
            Some((profile, page)) => {
                self.before.get_or_insert(current);
                (profile != current || page.is_some()).then_some((profile, page))
            }
            None => {
                let before = self.before.take()?;
                (previous.is_some_and(|(profile, _)| profile == current) && before != current).then_some((before, None))
            }
        }
    }
}

/// The program in front wins, then those that only have to be open.
fn wanted(rules: &[(Uuid, Vec<AppRule>)], front: &str, open: &[String]) -> Option<Place> {
    let find = |is_match: &dyn Fn(&AppRule) -> bool| {
        rules.iter().find_map(|(profile, apps)| apps.iter().find(|rule| is_match(rule)).map(|rule| (*profile, rule.page_id)))
    };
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
        let Some((profile_id, page_id)) = follower.follow(wanted(&rules, &front, &open), current) else { continue };
        let page = page_id.map(|page_id| Command::PageActivate { page_id });
        for command in [Some(Command::ProfileActivate { profile_id }), page].into_iter().flatten() {
            if let Err(error) = core.dispatch(command) {
                log::warn!("profile not shown: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_programs_but_not_against_the_user() {
        let [home, game, music] = [Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3)];
        let wants = |profile| Some((profile, None));
        let mut follower = Follower::default();
        assert_eq!(follower.follow(None, home), None);
        assert_eq!(follower.follow(wants(game), home), None, "maybe only passing by");
        assert_eq!(follower.follow(wants(game), home), wants(game));
        assert_eq!(follower.follow(wants(game), music), None, "the user chose something else during the game");
        assert_eq!(follower.follow(None, music), None);
        assert_eq!(follower.follow(None, music), None, "and keeps it after the game");

        follower.follow(wants(game), music);
        assert_eq!(follower.follow(wants(game), music), wants(game));
        follower.follow(None, game);
        assert_eq!(follower.follow(None, game), wants(music), "back to what was there before");
    }

    #[test]
    fn each_program_has_its_page() {
        let [home, work] = [Uuid::from_u128(1), Uuid::from_u128(2)];
        let [browser, code] = [Some((work, Some(Uuid::from_u128(3)))), Some((work, Some(Uuid::from_u128(4))))];
        let mut follower = Follower::default();
        follower.follow(browser, home);
        assert_eq!(follower.follow(browser, home), browser);
        assert_eq!(follower.follow(browser, work), None, "the user may turn the page");
        follower.follow(code, work);
        assert_eq!(follower.follow(code, work), code, "same profile, other page");
        follower.follow(None, work);
        assert_eq!(follower.follow(None, work), Some((home, None)));
    }

    #[test]
    fn the_program_in_front_wins() {
        let rule = |app: &str, while_open| AppRule { app: app.into(), name: String::new(), while_open, page_id: None };
        let [game, video] = [Uuid::from_u128(1), Uuid::from_u128(2)];
        let rules = [(game, vec![rule("Game.exe", true)]), (video, vec![rule("player.exe", false)])];
        let open = ["GAME.EXE".to_owned(), "player.exe".to_owned()];
        assert_eq!(wanted(&rules, "Player.exe", &open), Some((video, None)));
        assert_eq!(wanted(&rules, "discord.exe", &open), Some((game, None)), "still open behind");
        assert_eq!(wanted(&rules, "discord.exe", &open[1..]), None);
    }
}
