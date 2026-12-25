//! REM-009.2: injected write, sync, rename, directory-sync and commit
//! failures, and failed file removals, for the current v2 [`Library`].
//!
//! Each test fails one operation at every point it reaches each kind of
//! fault, one point per run: a write fails short with ENOSPC (half its
//! bytes written), a file or directory sync fails with EIO, a rename or a
//! transaction commit fails with ENOSPC, a file removal fails with EIO. After each failure the library is
//! reopened, as an app would after the error, and must show either the old
//! state or the new one, whole and readable, with no staging, pending or
//! orphaned file. Retrying without the fault then reaches the new state.
use std::path::{Path, PathBuf};

use super::kill::{assert_settled, downloads, family, kepler, old_page, OFFICIAL_FAMILY};
use super::*;
use crate::fault::{self, Op};
use crate::library::{PackState, SearchHealth};

// The operating system's own codes: a full disk and a device error.
const ENOSPC: i32 = if cfg!(windows) { 112 } else { 28 };
const EIO: i32 = if cfg!(windows) { 1117 } else { 5 };
const FAULTS: [(Op, i32); 6] = [
    (Op::Write, ENOSPC),
    (Op::Sync, EIO),
    (Op::Rename, ENOSPC),
    (Op::DirSync, EIO),
    (Op::Commit, ENOSPC),
    (Op::Remove, EIO),
];

/// For every fault kind, fail the `nth` matching operation of `action`
/// for n = 0, 1, … until the action no longer reaches an nth one. Each run
/// starts from a fresh `setup`; after a failure the library is reopened and
/// `consistent` checked, then `action` is retried without faults and
/// `finished` checked. Returns how many failure points were exercised.
fn sweep(
    name: &str,
    setup: impl Fn(&Path) -> Library,
    action: impl Fn(&Library, &Path) -> Result<(), LibraryError>,
    consistent: impl Fn(&Library, &Path, &str),
    finished: impl Fn(&Library, &Path),
) -> usize {
    let mut points = 0;
    for (op, errno) in FAULTS {
        let before = points;
        for nth in 0.. {
            let base = temp_root(&format!("fault-{name}"));
            let library = setup(&base);
            fault::arm(op, nth, errno);
            let result = action(&library, &base);
            let fired = fault::disarm();
            let at = format!("{name}: {op:?} #{nth}");
            if !fired {
                result.unwrap_or_else(|error| panic!("{at}: failed without a fault: {error}"));
                finished(&library, &base);
                let _ = std::fs::remove_dir_all(&base);
                break;
            }
            // A removal that fails after its change is committed is left
            // for the next open to finish (the pack's file, a released saved
            // object): success is then right, if the reopen below settles it.
            assert!(
                result.is_err() || op == Op::Remove,
                "{at}: a failed {op:?} was reported as success"
            );
            points += 1;
            drop(library);
            let library = reopen(&base);
            consistent(&library, &base, &at);
            match action(&library, &base) {
                Ok(()) | Err(LibraryError::AlreadyInstalled) => {}
                Err(error) => panic!("{at}: retry failed: {error}"),
            }
            finished(&library, &base);
            drop(library);
            let _ = std::fs::remove_dir_all(&base);
        }
        eprintln!("{name}: {op:?} failed at {} points", points - before);
    }
    points
}

fn root(base: &Path) -> PathBuf {
    base.join("library")
}

fn reopen(base: &Path) -> Library {
    let library = open(&root(base));
    if base.join("saved").exists() {
        library.use_old_saves(base);
    }
    library
}

/// Every listed pack is ready, its articles read, its file is the only one
/// beside it; search covers the library; nothing is left unsettled.
fn packs_whole(library: &Library, base: &Path, at: &str) {
    let root = root(base);
    let packs = library.packs().unwrap();
    for pack in &packs {
        assert_eq!(pack.state, PackState::Ready, "{at}: {pack:?}");
    }
    let mut files = files_in(&root.join("packs"));
    files.retain(|name| name.ends_with(".wpack"));
    assert_eq!(
        files.len(),
        packs.len(),
        "{at}: stray or missing pack files"
    );
    assert_eq!(library.search_health(), SearchHealth::Ready, "{at}");
    assert_settled(library, &root);
}

fn with_biology(base: &Path) -> Library {
    let library = open(&root(base));
    install(&library, &biology().bytes()).unwrap();
    library
}

fn second() -> ArticlePack {
    ArticlePack::new(
        "enwiki/fault/02",
        vec![(
            article(90, "Comet", 9, "A comet has a coma and a tail."),
            vec![],
        )],
    )
}

#[test]
fn a_failed_install_leaves_the_library_as_it_was() {
    let points = sweep(
        "install",
        with_biology,
        |library, _| install(library, &second().bytes()).map(|_| ()),
        |library, base, at| {
            packs_whole(library, base, at);
            assert_eq!(
                library.article("enwiki", 12).unwrap().unwrap().title,
                "Cell"
            );
            // The new pack is wholly there or not at all.
            let comet = library.article("enwiki", 90).unwrap();
            assert_eq!(
                search_titles(library, "coma").len(),
                usize::from(comet.is_some())
            );
        },
        |library, base| {
            packs_whole(library, base, "after retry");
            assert_eq!(library.packs().unwrap().len(), 2);
            assert_eq!(search_titles(library, "coma"), vec!["Comet"]);
        },
    );
    assert!(points >= FAULTS.len(), "only {points} failure points");
}

/// REM-021.6: when the storage fails an install, the clean-up of what it had
/// staged can fail with it. Trying again without restarting the app must
/// then install the pack, not report it already installed.
#[test]
fn a_pack_whose_clean_up_also_failed_installs_on_the_next_try() {
    let comet = second().bytes();
    let mut points = 0;
    for nth in 0.. {
        let base = temp_root("fault-leftover");
        let library = with_biology(&base);
        fault::arm_storage_gone(nth, EIO);
        let result = install(&library, &comet);
        if !fault::disarm() {
            result.unwrap();
            let _ = std::fs::remove_dir_all(&base);
            break;
        }
        points += 1;
        let at = format!("storage gone after {nth} operations");
        let header = wiki_pack_format::v2::container::read_header(&mut comet.as_slice(), u64::MAX);
        let digest = header.unwrap().digest_hex();
        let published = library
            .packs()
            .unwrap()
            .iter()
            .any(|pack| pack.digest == digest);
        if !published {
            assert!(
                !library.is_installed(comet.as_slice(), u64::MAX).unwrap(),
                "{at}: reported installed"
            );
            install(&library, &comet).unwrap_or_else(|error| panic!("{at}: {error:?}"));
        }
        assert_eq!(search_titles(&library, "coma"), vec!["Comet"], "{at}");
        drop(library);
        let _ = std::fs::remove_dir_all(&base);
    }
    assert!(points > 0);
}

#[test]
fn a_failed_supersede_leaves_exactly_one_readable_version() {
    let points = sweep(
        "supersede",
        |base| {
            let library = open(&root(base));
            install(&library, &kepler(OFFICIAL_FAMILY, 1)).unwrap();
            library
        },
        |library, _| install(library, &kepler(OFFICIAL_FAMILY, 2)).map(|_| ()),
        |library, base, at| {
            packs_whole(library, base, at);
            let versions = family(library, OFFICIAL_FAMILY);
            assert_eq!(versions.len(), 1, "{at}: {versions:?}");
            let article = library.article("enwiki", 7).unwrap().unwrap();
            assert_eq!(article.revision.revision_id, 100 + versions[0].version);
            assert_eq!(search_titles(library, "Kepler"), vec!["Kepler"]);
        },
        |library, base| {
            packs_whole(library, base, "after retry");
            assert_eq!(family(library, OFFICIAL_FAMILY)[0].version, 2);
        },
    );
    assert!(points >= FAULTS.len(), "only {points} failure points");
}

#[test]
fn a_failed_pack_removal_leaves_it_whole_or_gone() {
    let points = sweep(
        "remove",
        |base| {
            let library = with_biology(base);
            install(&library, &second().bytes()).unwrap();
            library
        },
        |library, _| {
            let digest = family(library, "enwiki/fault/02")
                .first()
                .map(|pack| pack.digest.clone());
            match digest {
                Some(digest) => library.remove(&digest),
                None => Ok(()),
            }
        },
        |library, base, at| {
            packs_whole(library, base, at);
            let listed = !family(library, "enwiki/fault/02").is_empty();
            assert_eq!(
                library.article("enwiki", 90).unwrap().is_some(),
                listed,
                "{at}"
            );
            assert_eq!(
                library.article("enwiki", 12).unwrap().unwrap().title,
                "Cell"
            );
        },
        |library, base| {
            packs_whole(library, base, "after retry");
            assert!(family(library, "enwiki/fault/02").is_empty());
            assert!(search_titles(library, "coma").is_empty());
        },
    );
    assert!(points >= 1, "no failure points");
}

#[test]
fn a_failed_save_keeps_the_earlier_save_and_leaves_no_files() {
    let (first, second) = (png(4, 1), png(5, 2));
    let earlier = saved_with(1, "Alpha", 10, &[&first]);
    let newer = saved_with(1, "Alpha", 11, &[&second, &first]);
    let points = sweep(
        "save",
        |base| {
            let library = open(&root(base));
            save(&library, base, &earlier, &[&first], 1);
            library
        },
        |library, base| {
            let dir = image_dir(base, &[&second, &first]);
            library.save_article(&newer, &dir, 2).map(|_| ())
        },
        |library, base, at| {
            assert_settled(library, &root(base));
            let read = library.open_saved_article(&key(1)).unwrap().unwrap();
            assert!(read == earlier || read == newer, "{at}: neither copy reads");
            for media in &read.media {
                let sha = media.sha256.as_ref().unwrap();
                assert!(library.image(sha).unwrap().is_some(), "{at}: image lost");
            }
        },
        |library, base| {
            assert_settled(library, &root(base));
            assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), newer);
        },
    );
    assert!(points >= FAULTS.len() - 1, "only {points} failure points");
}

#[test]
fn a_failed_saved_removal_leaves_the_save_whole_or_gone() {
    let image = png(4, 1);
    let alpha = saved_with(1, "Alpha", 10, &[&image]);
    let points = sweep(
        "unsave",
        |base| {
            let library = open(&root(base));
            save(&library, base, &alpha, &[&image], 1);
            library
        },
        |library, _| library.remove_saved_article(&key(1)).map(|_| ()),
        |library, base, at| {
            assert_settled(library, &root(base));
            if let Some(read) = library.open_saved_article(&key(1)).unwrap() {
                assert_eq!(read, alpha, "{at}");
                assert!(library.image(&sha(&image)).unwrap().is_some(), "{at}");
            }
        },
        |library, base| {
            assert_settled(library, &root(base));
            assert!(library.saved_articles().unwrap().is_empty());
            assert!(library.image(&sha(&image)).unwrap().is_none());
        },
    );
    assert!(points >= 1, "no failure points");
}

#[test]
fn a_failed_migration_keeps_every_save_readable() {
    const SAVES: u64 = 5;
    let points = sweep(
        "migrate",
        |base| {
            let dir = downloads(base);
            for page in 1..=SAVES {
                crate::saved_articles::save_article(base, &old_page(page), &dir, page).unwrap();
            }
            let library = open(&root(base));
            library.use_old_saves(base);
            library
        },
        |library, _| library.migrate_saved(&|| false, &mut |_| {}).map(|_| ()),
        |library, base, at| {
            assert_settled(library, &root(base));
            for page in 1..=SAVES {
                let read = if library.saved_article(&key(page)).unwrap().is_some() {
                    library.open_saved_article(&key(page)).unwrap()
                } else {
                    crate::saved_articles::open_saved_article(base, &key(page)).unwrap()
                };
                assert_eq!(read, Some(old_page(page)), "{at}: page {page}");
            }
        },
        |library, base| {
            assert_settled(library, &root(base));
            assert!(!library.old_saves_remain().unwrap());
            for page in 1..=SAVES {
                assert_eq!(
                    library.open_saved_article(&key(page)).unwrap(),
                    Some(old_page(page))
                );
            }
        },
    );
    assert!(points >= 1, "no failure points");
}

/// REM-008.4: a full disk (ENOSPC) during a migration. The migration writes
/// no file bytes: it moves saved content and images in by rename and its
/// other writes are SQLite transactions, so the disk-full points are the
/// renames and the commits, which `a_failed_migration_keeps_every_save_readable`
/// sweeps with ENOSPC. This pins that the migration reaches no file write or
/// file sync, so the sweep's Write and Sync passes are not silently empty
/// for a path that does write: if a copy fallback is ever added to the
/// migration, this fails until that path is swept too.
#[test]
fn a_migration_makes_no_file_writes_so_a_full_disk_only_reaches_renames_and_commits() {
    for (op, errno) in [(Op::Write, ENOSPC), (Op::Sync, EIO)] {
        let base = temp_root("fault-migrate-no-writes");
        let dir = downloads(&base);
        for page in 1..=3 {
            crate::saved_articles::save_article(&base, &old_page(page), &dir, page).unwrap();
        }
        let library = open(&root(&base));
        library.use_old_saves(&base);
        fault::arm(op, 0, errno);
        let result = library.migrate_saved(&|| false, &mut |_| {});
        let fired = fault::disarm();
        assert!(!fired, "{op:?}: the migration reached a file {op:?}");
        result.unwrap();
        assert!(!library.old_saves_remain().unwrap());
        assert_settled(&library, &root(&base));
        for page in 1..=3 {
            assert_eq!(
                library.open_saved_article(&key(page)).unwrap(),
                Some(old_page(page))
            );
        }
        drop(library);
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// REM-008.4: the storage goes away partway through a migration (a removed
/// card): after the first `nth` operations, every write, sync, rename,
/// commit and removal fails with EIO for the rest of the batch. When the
/// storage is back and the library reopens, every save reads, from the
/// library or still from the old layout, nothing is left unsettled, and
/// the migration then finishes. Swept over the points the migration reaches.
#[test]
fn a_migration_whose_storage_goes_away_keeps_every_save_and_finishes_later() {
    // Two batches (MIGRATION_BATCH is 64), so a loss in the second leaves
    // the first committed: a partly migrated library.
    const SAVES: u64 = 66;
    // Every 11th point by default (about 30, across both batches); every
    // point with WIKI_STORAGE_GONE_FULL=1 (330 points, about 4 minutes).
    let stride = if std::env::var_os("WIKI_STORAGE_GONE_FULL").is_some() {
        1
    } else {
        11
    };
    let (mut points, mut partial) = (0, 0);
    for nth in (0..).step_by(stride) {
        let base = temp_root("fault-storage-gone");
        let dir = downloads(&base);
        for page in 1..=SAVES {
            crate::saved_articles::save_article(&base, &old_page(page), &dir, page).unwrap();
        }
        let library = open(&root(&base));
        library.use_old_saves(&base);
        fault::arm_storage_gone(nth, EIO);
        let result = library.migrate_saved(&|| false, &mut |_| {});
        let fired = fault::disarm();
        let at = format!("storage gone after {nth} operations");
        if !fired {
            result.unwrap_or_else(|error| panic!("{at}: failed without a fault: {error}"));
            break;
        }
        assert!(result.is_err(), "{at}: reported success");
        points += 1;
        // The storage is back: the app reopens the library.
        drop(library);
        let library = reopen(&base);
        assert_settled(&library, &root(&base));
        let mut moved = 0;
        for page in 1..=SAVES {
            let read = if library.saved_article(&key(page)).unwrap().is_some() {
                moved += 1;
                library.open_saved_article(&key(page)).unwrap()
            } else {
                crate::saved_articles::open_saved_article(&base, &key(page)).unwrap()
            };
            assert_eq!(read, Some(old_page(page)), "{at}: page {page}");
        }
        if 0 < moved && moved < SAVES {
            partial += 1;
        }
        library
            .migrate_saved(&|| false, &mut |_| {})
            .unwrap_or_else(|error| panic!("{at}: retry failed: {error}"));
        assert!(!library.old_saves_remain().unwrap(), "{at}");
        assert_settled(&library, &root(&base));
        for page in 1..=SAVES {
            assert_eq!(
                library.open_saved_article(&key(page)).unwrap(),
                Some(old_page(page)),
                "{at}: page {page} after the retry"
            );
        }
        drop(library);
        let _ = std::fs::remove_dir_all(&base);
    }
    eprintln!("storage gone: {points} points, {partial} left the library partly migrated");
    assert!(points >= 3, "only {points} points exercised");
    assert!(partial > 0, "no loss left the library partly migrated");
}

#[test]
fn a_failed_search_rebuild_keeps_the_published_index() {
    let expected = answers(&mixed_library(&temp_root("fault-rebuild-expected")));
    let points = sweep(
        "rebuild",
        |base| mixed_library(&root(base)),
        |library, _| library.rebuild_search(&|| false, &|_, _| {}).map(|_| ()),
        |library, base, at| {
            assert_eq!(library.check_search(true), SearchHealth::Ready, "{at}");
            assert_eq!(answers(library), expected, "{at}");
            assert_settled(library, &root(base));
        },
        |library, _| {
            assert_eq!(library.check_search(true), SearchHealth::Ready);
            assert_eq!(answers(library), expected);
        },
    );
    assert!(points >= 1, "no failure points");
}

/// Opening clears what an interrupted install, save or removal left. A
/// removal that fails there (a file another program holds, a device error)
/// must not stop the library opening: nothing refers to the file, and a
/// later open removes it.
#[test]
fn a_leftover_that_cannot_be_removed_does_not_stop_the_library_opening() {
    let mut points = 0;
    for nth in 0.. {
        let base = temp_root("fault-leftovers");
        let root = root(&base);
        let library = with_biology(&base);
        let image = png(4, 1);
        let alpha = saved_with(1, "Alpha", 10, &[&image]);
        save(&library, &base, &alpha, &[&image], 1);
        // A removal whose files stayed behind, still recorded as released.
        fault::arm(Op::Remove, 0, EIO);
        let _ = library.remove_saved_article(&key(1));
        assert!(fault::disarm(), "the removal removed no file");
        drop(library);
        let stray = root.join("packs").join(format!("{}.wpack", "0".repeat(64)));
        let part = root.join("incoming").join("1-1.part");
        let staged = root.join("incoming").join("save-1-1");
        std::fs::write(&stray, b"stray").unwrap();
        std::fs::write(&part, b"part").unwrap();
        std::fs::create_dir(&staged).unwrap();

        fault::arm(Op::Remove, nth, EIO);
        let opened = Library::open(&root, &keyring());
        let fired = fault::disarm();
        let library = opened.unwrap_or_else(|error| panic!("Remove #{nth}: {error}"));
        assert_eq!(
            library.article("enwiki", 12).unwrap().unwrap().title,
            "Cell"
        );
        drop(library);
        let library = reopen(&base);
        assert!(!stray.exists() && !part.exists() && !staged.exists());
        packs_whole(&library, &base, "after the next open");
        drop(library);
        let _ = std::fs::remove_dir_all(&base);
        if !fired {
            break;
        }
        points += 1;
    }
    assert!(points >= 4, "only {points} removals at open");
}

/// Corrupt bytes: a stored pack or saved object altered on disk is refused
/// when read, never served, and nothing else is affected. (Opening checks
/// pack headers only; content damage is caught when the damaged part is
/// read or the files are verified.)
#[test]
fn corrupted_stored_bytes_are_refused_and_nothing_else_is_affected() {
    let base = temp_root("fault-corrupt");
    let library = with_biology(&base);
    install(&library, &second().bytes()).unwrap();
    let image = png(4, 1);
    let alpha = saved_with(1, "Alpha", 10, &[&image]);
    save(&library, &base, &alpha, &[&image], 1);
    let root = root(&base);
    let saved = library.saved_article(&key(1)).unwrap().unwrap();
    let comet = family(&library, "enwiki/fault/02")[0].digest.clone();
    drop(library);

    let flip = |path: &Path, from_end: usize| {
        let mut bytes = std::fs::read(path).unwrap();
        let at = bytes.len() - from_end;
        bytes[at] ^= 1;
        std::fs::write(path, bytes).unwrap();
    };
    // The saved frame's last byte, and the last byte of the second pack's
    // article shard (just before its record table).
    flip(
        &root
            .join(crate::library::SAVED_OBJECTS_DIR)
            .join(&saved.record_sha256[..2])
            .join(&saved.record_sha256),
        1,
    );
    let records = second().parts().1[1].1.len();
    flip(
        &root.join("packs").join(format!("{comet}.wpack")),
        records + 1,
    );

    let library = open(&root);
    assert!(library.open_saved_article(&key(1)).is_err());
    assert_eq!(library.image(&sha(&image)).unwrap().unwrap().1, image);
    assert!(library.article("enwiki", 90).is_err());
    let failed: Vec<_> = library
        .verify_files()
        .unwrap()
        .into_iter()
        .filter(|(_, outcome)| outcome.is_err())
        .collect();
    assert_eq!(failed.len(), 1, "{failed:?}");
    // The undamaged pack and the search over it are untouched.
    assert_eq!(
        library.article("enwiki", 12).unwrap().unwrap().title,
        "Cell"
    );
    assert_eq!(search_titles(&library, "basic unit"), vec!["Cell"]);
    let _ = std::fs::remove_dir_all(&base);
}
