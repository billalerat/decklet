use std::{fs, io::Write, path::Path};

use super::*;
use crate::model::ImageStyle;

/// A 2 × 2 PNG with these pixels.
fn png(pixels: [[u8; 4]; 4]) -> Vec<u8> {
    crate::pictures::encode_png(2, 2, pixels.as_flattened()).unwrap()
}

const WHITE: [u8; 4] = [255; 4];
const RED: [u8; 4] = [255, 0, 0, 255];
const NOTHING: [u8; 4] = [0; 4];

fn zip(path: &Path, files: &[(&str, &[u8])]) {
    let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, data) in files {
        writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}

fn query(text: &str, source: Source) -> Query {
    Query { text: text.into(), source, pack: None, offset: 0, limit: 20 }
}

#[test]
fn every_french_word_finds_something() {
    let library = Library::default();
    let lost: Vec<_> = search::french_words()
        .filter(|word| library.search(&[], &query(word, Source::Lines)).total == 0)
        // Only drawn in packs of games.
        .filter(|word| !["mitrailleuse", "stratageme", "tourelle", "tuer"].contains(word))
        .collect();
    assert_eq!(lost, Vec::<&str>::new());
    let missing: Vec<_> = USUAL.iter().filter(|id| library.catalog(&[]).get(id).is_none()).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn puts_the_expected_icon_first() {
    let library = Library::default();
    let first = |text: &str| library.search(&[], &query(text, Source::All)).icons.first().map(|icon| icon.id.clone()).unwrap_or_default();
    for (text, id) in [
        ("micro", "lines/mic"),
        ("casque", "lines/headphones"),
        ("fusée", "lines/rocket"),
        ("dossier", "lines/folder"),
        ("discord", "logos/discord"),
        ("apple music", "logos/applemusic"),
        ("rockstar", "logos/rockstargames"),
        ("chrome", "logos/googlechrome"),
    ] {
        assert_eq!(first(text), id, "{text}");
    }
}

#[test]
fn reads_the_packs_of_the_user() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let cutout = png([WHITE, NOTHING, NOTHING, NOTHING]);
    let tile = png([RED, WHITE, RED, WHITE]);
    zip(
        &root.join("rouge.streamDeckIconPack"),
        &[
            ("a.sdIconPack/manifest.json", b"\xef\xbb\xbf{\"Name\":\"Logos rouges\"}"),
            ("a.sdIconPack/icons.json", br#"[{"path":"adobe_018_D_C09.png","name":"adobe 018 D C09","tags":["dessin"]}]"#),
            ("a.sdIconPack/icons/adobe_018_D_C09.png", &tile),
            ("a.sdIconPack/icons/Find-Next.png", &cutout),
            ("a.sdIconPack/icon.png", &tile),
        ],
    );
    fs::create_dir_all(root.join("jeu/Eagle")).unwrap();
    fs::write(root.join("jeu/Eagle/HD2-E5.png"), &tile).unwrap();
    fs::write(root.join("jeu/notes.txt"), "rien").unwrap();
    zip(&root.join("jeu/Eagle/Eagle 500kg Bomb.streamDeckAction"), &[("x/manifest.json", b"{}"), ("x/Images/a.png", &tile)]);
    fs::write(root.join("cassé.streamDeckIconPack"), "pas un zip").unwrap();

    let library = Library::default();
    let folders = [root.to_owned()];
    let packs = library.packs(&folders);
    let summary: Vec<_> = packs.iter().map(|pack| (pack.name.as_str(), pack.count)).collect();
    assert_eq!(summary, [("jeu", 2), ("Logos rouges", 2)]);

    let names = |text: &str| library.search(&folders, &query(text, Source::Packs)).icons.into_iter().map(|icon| icon.name).collect::<Vec<_>>();
    assert_eq!(names("dessin"), ["adobe"]);
    assert_eq!(names("aigle bombe"), ["Eagle 500kg Bomb"]);
    let only = Query { pack: Some(packs[1].id.clone()), ..query("", Source::Packs) };
    assert_eq!(library.search(&folders, &only).total, 2);

    let files = ConfigFiles::open(root.join("config")).unwrap();
    let choose = |text: &str| {
        let id = library.search(&folders, &query(text, Source::All)).icons[0].id.clone();
        library.choose(&folders, &files, &id).unwrap()
    };
    let style = |chosen: &Chosen| match &chosen.icon {
        Icon::Image { file, style } => (*style, files.read_image(file).unwrap().1),
        other => panic!("{other:?}"),
    };
    assert_eq!(style(&choose("find next")), (ImageStyle::Ink, "image/png"), "white on nothing takes the ink of the key");
    assert_eq!(style(&choose("500kg")), (ImageStyle::Tile, "image/png"));
    let logo = choose("discord");
    assert_eq!((style(&logo), logo.color.as_deref()), ((ImageStyle::Ink, "image/svg+xml"), Some("#5865f2")));
    assert!(library.read(&folders, "pack/../../secret").is_none());
}
