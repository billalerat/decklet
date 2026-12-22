//! Finds icons by their English names, from words in French or English, with or without accents.

use std::sync::OnceLock;

/// The words of an icon, ready to be compared.
pub struct Words {
    name: Vec<String>,
    tags: Vec<String>,
}

impl Words {
    pub fn new<'a>(name: &str, tags: impl Iterator<Item = &'a str>) -> Self {
        Self { name: split(name), tags: tags.flat_map(split).collect() }
    }
}

/// What the user typed: for each word, itself and its translations.
pub struct Wanted(Vec<Vec<Alternative>>);

struct Alternative {
    word: String,
    /// What the user typed may be incomplete. A translation is not, and the first one is the best.
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// `is_french`: a complete word of the dictionary. A brand that happens to contain it comes later.
    Typed { is_french: bool },
    Translated { rank: u32 },
}

impl Wanted {
    pub fn new(text: &str) -> Self {
        let word = |typed: String| {
            let mut alternatives: Vec<_> = translations(&typed).map(|(rank, word)| Alternative { word: word.into(), kind: Kind::Translated { rank } }).collect();
            let is_french = dictionary().iter().any(|(french, _)| *french == typed);
            alternatives.push(Alternative { word: typed, kind: Kind::Typed { is_french } });
            alternatives
        };
        Self(split(text).into_iter().filter(|word| !SMALL_WORDS.contains(&word.as_str())).map(word).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// None when one of the words has nothing to do with this icon.
    pub fn score(&self, icon: &Words) -> Option<u32> {
        let mut total = 0;
        for alternatives in &self.0 {
            total += alternatives.iter().map(|alternative| alternative.score(icon)).max().filter(|score| *score > 0)?;
        }
        Some(total)
    }
}

impl Alternative {
    fn score(&self, icon: &Words) -> u32 {
        let word = self.word.as_str();
        let is_typed = matches!(self.kind, Kind::Typed { .. });
        let is_french = self.kind == Kind::Typed { is_french: true };
        let is_start = |candidate: &String| is_typed && word.len() >= 2 && candidate.starts_with(word);
        let penalty = match self.kind {
            Kind::Typed { is_french } => if is_french { 12 } else { 0 },
            Kind::Translated { rank } => 3 + 2 * rank.min(5),
        };
        let has = |words: &[String]| word.split('-').all(|part| words.iter().any(|candidate| candidate == part));
        let score: u32 = if word.contains('-') {
            // A compound, such as "mic-off", is one idea.
            match (icon.name.iter().map(String::as_str).eq(word.split('-')), has(&icon.name), has(&icon.tags)) {
                (true, ..) => 100,
                (_, true, _) => 76,
                (.., true) => 44,
                _ => return 0,
            }
        } else if icon.name.first().is_some_and(|first| first == word) {
            // "mic" before "mic off", then "book mic".
            match icon.name.len() {
                1 => 100,
                2 => 84,
                _ => 76,
            }
        } else if icon.name.iter().any(|candidate| candidate == word) {
            76
        } else if icon.name.iter().any(is_start) {
            58
        } else if icon.tags.iter().any(|candidate| candidate == word) {
            44
        } else if icon.tags.iter().any(is_start) {
            26
        } else if is_typed && !is_french && word.len() >= 3 && icon.name.iter().any(|candidate| candidate.contains(word)) {
            14
        } else {
            return 0;
        };
        score.saturating_sub(penalty).max(1)
    }
}

/// Words that say nothing about a picture.
const SMALL_WORDS: &[&str] = &[
    "de", "du", "des", "la", "le", "les", "un", "une", "d", "l", "et", "a", "au", "aux", "en", "sous", "vous", "the", "of",
];

fn dictionary() -> &'static [(&'static str, Vec<&'static str>)] {
    static DICTIONARY: OnceLock<Vec<(&str, Vec<&str>)>> = OnceLock::new();
    DICTIONARY.get_or_init(|| {
        include_str!("french.txt")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once(':'))
            .map(|(french, english)| (french, english.split_whitespace().collect()))
            .collect()
    })
}

/// English words for a French one, complete or being typed, singular or plural.
fn translations(typed: &str) -> impl Iterator<Item = (u32, &'static str)> {
    let singular = typed.strip_suffix(['s', 'x']).filter(|word| word.len() >= 3).unwrap_or(typed).to_owned();
    let typed = typed.to_owned();
    dictionary()
        .iter()
        .filter(move |(french, _)| *french == typed || *french == singular || (typed.len() >= 3 && french.starts_with(typed.as_str())))
        .flat_map(|(_, english)| (0..).zip(english.iter().copied()))
}

/// Lower case, no accents, cut at anything that is not a letter or a digit, and between "fooBar".
fn split(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut was_lower = false;
    for letter in text.chars() {
        if !letter.is_alphanumeric() {
            words.push(String::new());
            was_lower = false;
            continue;
        }
        if letter.is_uppercase() && was_lower {
            words.push(String::new());
        }
        was_lower = letter.is_lowercase();
        let word = words.last_mut().expect("never empty");
        for letter in letter.to_lowercase() {
            match letter {
                'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => word.push('a'),
                'é' | 'è' | 'ê' | 'ë' => word.push('e'),
                'î' | 'ï' | 'í' => word.push('i'),
                'ô' | 'ö' | 'ó' | 'õ' => word.push('o'),
                'ù' | 'û' | 'ü' | 'ú' => word.push('u'),
                'ç' => word.push('c'),
                'ñ' => word.push('n'),
                'œ' => word.push_str("oe"),
                'æ' => word.push_str("ae"),
                other => word.push(other),
            }
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

#[cfg(test)]
pub fn french_words() -> impl Iterator<Item = &'static str> {
    dictionary().iter().map(|(french, _)| *french)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_names_into_words() {
        assert_eq!(split("Écran d’Accueil"), ["ecran", "d", "accueil"]);
        assert_eq!(split("HD2-Page_EagleCœur 500kg"), ["hd2", "page", "eagle", "coeur", "500kg"]);
    }

    #[test]
    fn understands_french() {
        let mic = Words::new("mic", ["record", "sound"].into_iter());
        let mic_off = Words::new("mic-off", ["record", "mute"].into_iter());
        let score = |text: &str, icon: &Words| Wanted::new(text).score(icon);
        for text in ["mic", "micro", "Micros", "le micro"] {
            assert!(score(text, &mic) > score(text, &mic_off) && score(text, &mic_off).is_some(), "{text}");
        }
        assert!(score("micro muet", &mic_off) > score("micro muet", &mic));
        assert_eq!(score("fusée", &mic), None);
        assert!(Wanted::new("  de la ").is_empty());
    }
}
