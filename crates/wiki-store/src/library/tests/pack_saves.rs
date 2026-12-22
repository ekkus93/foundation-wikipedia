//! Saves made from installed packs (owner decision 18b): their images are
//! read from the pack's volume while it stays, and copied into the saved
//! store before it goes.

use std::path::Path;

use super::*;
use crate::fault::{self, Op};
use crate::library::{lock, SAVED_OBJECTS_DIR};

const VOLUME: &str = "enwiki/images/biology/01";

fn key() -> ArticleKey {
    ArticleKey {
        project: "enwiki".into(),
        page_id: 12,
    }
}

fn picture() -> Vec<u8> {
    png(9, 9)
}

fn media() -> Vec<wiki_model::MediaAsset> {
    vec![wiki_model::MediaAsset {
        source_url: "https://upload.wikimedia.org/wikipedia/commons/a/ab/Cell.png".into(),
        mime_type: "image/png".into(),
        sha256: Some(sha(&picture())),
        license: "CC0".into(),
        creator: "Synthetic".into(),
        attribution: "Synthetic".into(),
        is_av_preview: false,
        derivation: None,
    }]
}

/// An article pack whose one article shows [`picture`], from [`VOLUME`].
fn illustrated(origin: Origin) -> Vec<u8> {
    let mut cell = article(12, "Cell", 100, "A cell.");
    cell.media = media();
    let mut pack = ArticlePack::new("enwiki/pictures/01", vec![(cell, vec![])]);
    pack.origin = origin;
    pack.volumes = vec![VOLUME];
    pack.bytes()
}

/// Both installed and the article saved; returns the volume's digest, the
/// article pack already removed so the volume may go.
fn saved_from_packs(library: &Library) -> String {
    let volume = install(library, &volume(VOLUME, 1, &[("image/png", picture())])).unwrap();
    let pack = install(library, &illustrated(custom())).unwrap();
    let report = library.save_pack_article(&key(), 1).unwrap().unwrap();
    assert_eq!(report.missing_images, 0);
    assert_eq!(report.shared_image_bytes, picture().len() as u64);
    library.remove(&pack.digest).unwrap();
    volume.digest
}

fn own_copy(root: &Path) -> std::path::PathBuf {
    let name = sha(&picture());
    root.join(SAVED_OBJECTS_DIR).join(&name[..2]).join(name)
}

fn shows_the_picture(library: &Library, at: &str) {
    let found = library.image(&sha(&picture())).unwrap();
    assert_eq!(found, Some(("image/png".into(), picture())), "{at}");
}

#[test]
fn a_failure_while_copying_a_saves_images_keeps_the_volume() {
    for (op, errno) in [
        (Op::Write, 28),
        (Op::Sync, 5),
        (Op::Rename, 28),
        (Op::DirSync, 5),
        (Op::Commit, 28),
    ] {
        let mut failures = 0;
        for nth in 0.. {
            let root = temp_root("pack-save-fault");
            let library = open(&root);
            let volume = saved_from_packs(&library);
            assert!(!own_copy(&root).exists(), "copied while installed");
            fault::arm(op, nth, errno);
            let result = library.remove(&volume);
            let fired = fault::disarm();
            let at = format!("{op:?} #{nth}");
            drop(library);
            let library = open(&root);
            shows_the_picture(&library, &at);
            if fired {
                assert!(result.is_err(), "{at}");
                failures += 1;
                match library.remove(&volume) {
                    Ok(()) | Err(LibraryError::NotInstalled) => {}
                    Err(error) => panic!("{at}: retry: {error}"),
                }
            } else {
                result.unwrap();
            }
            assert!(library.packs().unwrap().is_empty(), "{at}");
            assert!(own_copy(&root).exists(), "{at}");
            shows_the_picture(&library, &at);
            assert!(library.remove_saved_article(&key()).unwrap());
            assert!(!own_copy(&root).exists(), "{at}");
            let _ = std::fs::remove_dir_all(&root);
            if !fired {
                break;
            }
        }
        assert!(failures > 0, "{op:?} was never reached");
    }
}

#[test]
fn a_damaged_volume_neither_breaks_a_save_nor_blocks_its_removal() {
    let root = temp_root("pack-save-damaged");
    let library = open(&root);
    let volume = saved_from_packs(&library);
    let file = root.join("images").join(format!("{volume}.wpack"));
    let mut bytes = std::fs::read(&file).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xff;
    std::fs::write(&file, bytes).unwrap();
    // The save cannot show the image, and says so rather than failing.
    assert_eq!(library.image(&sha(&picture())).unwrap_or(None), None);
    library.remove(&volume).unwrap();
    assert!(!own_copy(&root).exists());
    assert_eq!(library.image(&sha(&picture())).unwrap(), None);
    let missing = library.missing_images("", &[sha(&picture())]).unwrap();
    assert_eq!(missing.len(), 1);
    assert!(library.open_saved_article(&key()).unwrap().is_some());
}

#[test]
fn a_volume_whose_file_is_gone_leaves_the_save_openable() {
    let root = temp_root("pack-save-gone");
    let library = open(&root);
    let volume = saved_from_packs(&library);
    drop(library);
    std::fs::remove_file(root.join("images").join(format!("{volume}.wpack"))).unwrap();
    let library = open(&root);
    assert_eq!(library.image(&sha(&picture())).unwrap(), None);
    assert_eq!(
        library
            .missing_images("", &[sha(&picture())])
            .unwrap()
            .len(),
        1
    );
    assert!(library.open_saved_article(&key()).unwrap().is_some());
    library.remove(&volume).unwrap();
    assert!(library.remove_saved_article(&key()).unwrap());
}

#[test]
fn a_newer_volume_without_a_saved_image_leaves_the_save_its_copy() {
    let root = temp_root("pack-save-superseded");
    let library = open(&root);
    // An official family, so the newer volume replaces the older.
    install(
        &library,
        &official_volume(VOLUME, 1, &[("image/png", picture())]),
    )
    .unwrap();
    install(&library, &illustrated(official())).unwrap();
    library.save_pack_article(&key(), 1).unwrap().unwrap();
    install(
        &library,
        &official_volume(VOLUME, 2, &[("image/png", png(10, 10))]),
    )
    .unwrap();
    assert_eq!(files_in(&root.join("images")).len(), 1);
    assert!(own_copy(&root).exists());
    shows_the_picture(&library, "after the update");
}

#[test]
fn a_library_from_before_saves_kept_a_licence_gains_the_column() {
    let root = temp_root("pack-save-v6");
    let library = open(&root);
    let volume = saved_from_packs(&library);
    lock(&library.conn)
        .execute_batch("ALTER TABLE saved DROP COLUMN text_license; PRAGMA user_version = 6;")
        .unwrap();
    drop(library);
    let library = open(&root);
    assert_eq!(library.saved_text_license(&key()).unwrap(), None);
    assert!(library.open_saved_article(&key()).unwrap().is_some());
    library.remove(&volume).unwrap();
    shows_the_picture(&library, "upgraded");
}
