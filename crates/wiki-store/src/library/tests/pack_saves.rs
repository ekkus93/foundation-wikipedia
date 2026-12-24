//! Saves made from installed packs (owner decisions 18b and 18c): the save
//! copies its images, so it stands on its own whatever happens to the pack.

use std::path::{Path, PathBuf};

use super::*;
use crate::fault::{self, Op};
use crate::library::DATABASE;
use crate::library::{lock, INCOMING_DIR, SAVED_OBJECTS_DIR};

const VOLUME: &str = "enwiki/images/biology/01";

fn key_of(page_id: u64) -> ArticleKey {
    ArticleKey {
        project: "enwiki".into(),
        page_id,
    }
}

fn key() -> ArticleKey {
    key_of(12)
}

fn pictures() -> [Vec<u8>; 2] {
    [png(9, 9), png(11, 11)]
}

fn media() -> Vec<wiki_model::MediaAsset> {
    pictures()
        .iter()
        .enumerate()
        .map(|(n, picture)| wiki_model::MediaAsset {
            source_url: format!("https://upload.wikimedia.org/wikipedia/commons/a/ab/{n}.png"),
            mime_type: "image/png".into(),
            sha256: Some(sha(picture)),
            license: "CC0".into(),
            creator: "Synthetic".into(),
            attribution: format!("Synthetic {n}"),
            is_av_preview: false,
            derivation: None,
        })
        .collect()
}

/// An article pack whose two articles each show both [`pictures`], from
/// [`VOLUME`].
fn illustrated(origin: Origin) -> Vec<u8> {
    let articles = [(12, "Cell"), (13, "Tissue")]
        .map(|(page, title)| {
            let mut found = article(page, title, 100, "A cell.");
            found.media = media();
            (found, vec![])
        })
        .to_vec();
    let mut pack = ArticlePack::new("enwiki/pictures/01", articles);
    pack.origin = origin;
    pack.volumes = vec![VOLUME];
    pack.bytes()
}

fn picture_volume() -> Vec<u8> {
    let [one, two] = pictures();
    volume(VOLUME, 1, &[("image/png", one), ("image/png", two)])
}

/// The volume and article pack installed; returns their digests.
fn installed(library: &Library) -> (String, String) {
    let volume = install(library, &picture_volume()).unwrap();
    let pack = install(library, &illustrated(custom())).unwrap();
    (volume.digest, pack.digest)
}

fn object(root: &Path, bytes: &[u8]) -> PathBuf {
    let name = sha(bytes);
    root.join(SAVED_OBJECTS_DIR).join(&name[..2]).join(name)
}

/// Files the saves hold.
fn objects(root: &Path) -> usize {
    std::fs::read_dir(root.join(SAVED_OBJECTS_DIR)).map_or(0, |dirs| {
        dirs.map(|dir| files_in(&dir.unwrap().path()).len()).sum()
    })
}

/// Every image of the saved copy reads byte for byte, with its credit, and
/// none is reported missing.
fn reads_whole(library: &Library, at: &str) {
    let saved = library.open_saved_article(&key()).unwrap().unwrap();
    assert_eq!(saved.media, media(), "{at}: credits");
    for picture in pictures() {
        let found = library.image(&sha(&picture)).unwrap();
        assert_eq!(found, Some(("image/png".into(), picture)), "{at}");
    }
    let wanted = pictures().map(|picture| sha(&picture));
    let missing = library.missing_images("", &wanted).unwrap();
    assert!(missing.is_empty(), "{at}: {missing:?}");
}

#[test]
fn saving_copies_the_images_while_the_pack_is_installed() {
    let root = temp_root("pack-save-copies");
    let library = open(&root);
    let (volume, pack) = installed(&library);
    let report = library.save_pack_article(&key(), 1).unwrap().unwrap();
    let size: u64 = pictures().iter().map(|p| p.len() as u64).sum();
    assert_eq!(report.missing_images, 0);
    assert_eq!(report.saved.images, 2);
    assert_eq!(report.saved.image_bytes, size);
    assert_eq!(report.shared_image_bytes, 0);
    for picture in pictures() {
        assert_eq!(std::fs::read(object(&root, &picture)).unwrap(), picture);
    }
    assert_eq!(objects(&root), 3, "the record and two images");
    library.remove(&pack).unwrap();
    library.remove(&volume).unwrap();
    reads_whole(&library, "packs removed");
    assert!(library.remove_saved_article(&key()).unwrap());
    assert_eq!(objects(&root), 0);
}

/// The volume file deleted or damaged behind the app's back, with the
/// article pack still installed or already removed.
#[test]
fn a_save_outlives_its_volume_file_being_lost_outside_the_app() {
    for delete in [true, false] {
        for keep_pack in [true, false] {
            let at = format!("delete={delete} keep_pack={keep_pack}");
            let root = temp_root("pack-save-lost");
            let library = open(&root);
            let (volume, pack) = installed(&library);
            library.save_pack_article(&key(), 1).unwrap().unwrap();
            if !keep_pack {
                library.remove(&pack).unwrap();
            }
            let file = root.join("images").join(format!("{volume}.wpack"));
            if delete {
                std::fs::remove_file(&file).unwrap();
            } else {
                // Every image byte, leaving the header readable.
                let mut bytes = std::fs::read(&file).unwrap();
                for picture in pictures() {
                    let start = bytes
                        .windows(picture.len())
                        .position(|w| w == picture)
                        .unwrap();
                    bytes[start + picture.len() - 1] ^= 0xff;
                }
                std::fs::write(&file, bytes).unwrap();
            }
            reads_whole(&library, &format!("{at}, still open"));
            drop(library);
            let library = open(&root);
            reads_whole(&library, &format!("{at}, reopened"));
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}

#[test]
fn a_failure_while_saving_leaves_nothing_half_written() {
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
            installed(&library);
            fault::arm(op, nth, errno);
            let result = library.save_pack_article(&key(), 1);
            let fired = fault::disarm();
            let at = format!("{op:?} #{nth}");
            if fired {
                failures += 1;
                assert!(result.is_err(), "{at}");
                assert_eq!(library.saved_article(&key()).unwrap(), None, "{at}");
                assert_eq!(objects(&root), 0, "{at}");
                assert!(files_in(&root.join(INCOMING_DIR)).is_empty(), "{at}");
                drop(library);
                let library = open(&root);
                assert_eq!(library.saved_article(&key()).unwrap(), None, "{at}");
                library.save_pack_article(&key(), 2).unwrap().unwrap();
                reads_whole(&library, &at);
                assert_eq!(objects(&root), 3, "{at}");
            } else {
                result.unwrap().unwrap();
            }
            let _ = std::fs::remove_dir_all(&root);
            if !fired {
                break;
            }
        }
        assert!(failures > 0, "{op:?} was never reached");
    }
}

#[test]
fn saves_share_an_image_and_the_last_one_frees_it() {
    let root = temp_root("pack-save-shared");
    let library = open(&root);
    installed(&library);
    library.save_pack_article(&key(), 1).unwrap().unwrap();
    let second = library.save_pack_article(&key_of(13), 1).unwrap().unwrap();
    let size: u64 = pictures().iter().map(|p| p.len() as u64).sum();
    assert_eq!(second.shared_image_bytes, size);
    assert_eq!(objects(&root), 4, "two records and two images");
    assert!(library.remove_saved_article(&key()).unwrap());
    assert_eq!(objects(&root), 3);
    assert!(library.remove_saved_article(&key_of(13)).unwrap());
    assert_eq!(objects(&root), 0);
}

/// Images that were not on the device are listed but not held: they are
/// read from their volume once it arrives, and saving again copies them.
#[test]
fn saving_again_copies_images_that_were_missing() {
    let root = temp_root("pack-save-missing");
    let library = open(&root);
    let pack = install(&library, &illustrated(custom())).unwrap();
    let report = library.save_pack_article(&key(), 1).unwrap().unwrap();
    assert_eq!(report.missing_images, 2);
    assert_eq!(report.saved.images, 2);
    assert_eq!(objects(&root), 1);
    assert!(!library.saved_images_to_add(&key()).unwrap());
    let volume = install(&library, &picture_volume()).unwrap();
    reads_whole(&library, "volume arrived");
    assert_eq!(objects(&root), 1, "nothing is copied until a save");
    assert!(library.saved_images_to_add(&key()).unwrap());
    let report = library.save_pack_article(&key(), 2).unwrap().unwrap();
    assert_eq!(report.missing_images, 0);
    assert_eq!(objects(&root), 3);
    assert!(!library.saved_images_to_add(&key()).unwrap());
    library.remove(&pack.digest).unwrap();
    library.remove(&volume.digest).unwrap();
    reads_whole(&library, "packs removed");
}

#[test]
fn a_newer_volume_without_a_saved_image_leaves_the_save_its_copy() {
    let root = temp_root("pack-save-superseded");
    let library = open(&root);
    let [one, two] = pictures();
    // An official family, so the newer volume replaces the older.
    install(
        &library,
        &official_volume(VOLUME, 1, &[("image/png", one), ("image/png", two)]),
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
    reads_whole(&library, "after the update");
}

#[test]
fn a_library_from_before_saves_kept_a_licence_gains_the_column() {
    let root = temp_root("pack-save-v6");
    let library = open(&root);
    installed(&library);
    library.save_pack_article(&key(), 1).unwrap().unwrap();
    drop(library);
    super::schema::as_version_6(&root, 0);
    rusqlite::Connection::open(root.join(DATABASE))
        .unwrap()
        .execute_batch("ALTER TABLE saved DROP COLUMN text_license")
        .unwrap();
    let library = open(&root);
    assert_eq!(library.saved_text_license(&key()).unwrap(), None);
    reads_whole(&library, "upgraded");
}

/// Unreleased builds wrote version 7 for the version 6 tables; such a
/// library is migrated like a version 6 one.
#[test]
fn a_version_7_library_is_migrated() {
    let root = temp_root("pack-save-v7");
    let library = open(&root);
    installed(&library);
    library.save_pack_article(&key(), 1).unwrap().unwrap();
    drop(library);
    super::schema::as_version_6(&root, 0);
    rusqlite::Connection::open(root.join(DATABASE))
        .unwrap()
        .pragma_update(None, "user_version", 7)
        .unwrap();
    let library = open(&root);
    let version: i64 = lock(&library.conn)
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 8);
    reads_whole(&library, "migrated");
}
