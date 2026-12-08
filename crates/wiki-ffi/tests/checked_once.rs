//! MOBPACK-002: a pack is checked in full once, then trusted at later
//! starts while none of its files change, so the first search after a
//! start does not wait for every pack to be checked again.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use wiki_ffi::android::LibraryError;

mod support;
use support::*;

/// Every installed file's modification time, set to one fixed old time:
/// settled, and the same again after the bytes are changed.
fn settle(dir: &Path) {
    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    for path in files(dir) {
        writable(&path, |file| file.set_modified(when).unwrap());
    }
}

/// Run `change` on a file opened for writing, then put back its exact
/// permissions (the installer leaves them owner-only).
fn writable(path: &Path, change: impl FnOnce(&fs::File)) {
    let original = fs::metadata(path).unwrap().permissions();
    let mut open = original.clone();
    #[allow(clippy::permissions_set_readonly_false)]
    open.set_readonly(false);
    fs::set_permissions(path, open).unwrap();
    change(&fs::File::options().write(true).open(path).unwrap());
    fs::set_permissions(path, original).unwrap();
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

/// Damage every shard byte without changing its size; the caller decides
/// whether the modification time moves.
fn damage_shards(snapshot: &Path) {
    let shards: Vec<_> = files(snapshot)
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "shard"))
        .collect();
    assert!(!shards.is_empty());
    for shard in shards {
        let bytes: Vec<u8> = fs::read(&shard).unwrap().iter().map(|b| b ^ 0x55).collect();
        writable(&shard, |mut file| file.write_all(&bytes).unwrap());
    }
}

/// "Hypotenuse" in maths-01 and "Right angle" in maths-02 (active),
/// installed and settled.
fn two_settled_packs(label: &str) -> (TestDir, PathBuf) {
    let dir = test_dir(label);
    let first = build_pack_of(
        &dir.0,
        "maths-01",
        vec![article(
            10,
            "Hypotenuse",
            "The hypotenuse is opposite the right angle.",
        )],
    );
    let second = build_pack_of(
        &dir.0,
        "maths-02",
        vec![article(
            20,
            "Right angle",
            "A right angle is a quarter turn.",
        )],
    );
    let library = library(&dir.0);
    for pack in [first, second] {
        library
            .install_pack(pack.to_string_lossy().into_owned(), true)
            .unwrap();
    }
    // As on the phone, a pack is active; here the sound one.
    library.activate("maths-02".into()).unwrap();
    let root = dir.0.join("library");
    settle(&root.join("snapshots"));
    (dir, root)
}

fn stamped(root: &Path, id: &str) -> bool {
    root.join("verified").join(id).is_file()
}

#[test]
fn a_pack_checked_once_is_trusted_at_the_next_start_until_a_file_changes() {
    let (dir, root) = two_settled_packs("checked-once");
    let maths_01 = root.join("snapshots/maths-01");

    // First start: both packs pass the full check and are stamped.
    let first = library(&dir.0);
    assert_eq!(first.prepare_packs().unwrap(), 2);
    assert!(stamped(&root, "maths-01") && stamped(&root, "maths-02"));
    drop(first);

    // Damage that only the full check would find at a start: same size,
    // same modification time.
    damage_shards(&maths_01);
    settle(&maths_01);

    // Next start: maths-01 is trusted, so it opens without the full check
    // (which would refuse it, as the next part shows)...
    let second = library(&dir.0);
    assert_eq!(second.prepare_packs().unwrap(), 2);
    // ...but every article read still checks its digest. Search leaves the
    // damaged pack out, and its stamp is dropped.
    let hits = second.search("hypotenuse right angle".into(), 10).unwrap();
    assert!(
        hits.iter().all(|hit| hit.snapshot_id == "maths-02"),
        "{hits:?}"
    );
    assert_eq!(second.open_page("enwiki".into(), 10).unwrap(), None);
    assert!(!stamped(&root, "maths-01"));
    // Activating a pack always runs the full check.
    assert_eq!(
        second.activate("maths-01".into()),
        Err(LibraryError::VerificationFailed)
    );
    drop(second);

    // The start after that checks maths-01 in full and refuses it.
    let third = library(&dir.0);
    assert_eq!(third.prepare_packs().unwrap(), 1);
}

#[test]
fn a_changed_file_brings_back_the_full_check() {
    let (dir, root) = two_settled_packs("checked-once-changed");
    let first = library(&dir.0);
    assert_eq!(first.prepare_packs().unwrap(), 2);
    drop(first);

    // The same damage, but the files' modification times move as they
    // would: the pack is checked in full and refused.
    damage_shards(&root.join("snapshots/maths-01"));
    let second = library(&dir.0);
    assert_eq!(second.prepare_packs().unwrap(), 1);
    assert!(!stamped(&root, "maths-01"));
    let hits = second.search("hypotenuse right angle".into(), 10).unwrap();
    assert!(
        hits.iter().all(|hit| hit.snapshot_id == "maths-02"),
        "{hits:?}"
    );
    assert!(!hits.is_empty());
}

#[test]
fn a_moved_library_freshly_changed_files_and_a_removed_pack_are_not_trusted() {
    let (dir, root) = two_settled_packs("checked-once-other");

    // A pack whose files changed in the last moments is not stamped yet.
    let fresh = test_dir("checked-once-fresh");
    let pack = build_pack_of(
        &fresh.0,
        "maths-03",
        vec![article(30, "Angle", "An angle is formed by two rays.")],
    );
    let other = library(&fresh.0);
    other
        .install_pack(pack.to_string_lossy().into_owned(), true)
        .unwrap();
    assert_eq!(other.prepare_packs().unwrap(), 1);
    assert!(!stamped(&fresh.0.join("library"), "maths-03"));

    // The stamp names where the pack was checked: a copy of the library
    // elsewhere, stamps and times included, is checked again in full.
    let first = library(&dir.0);
    assert_eq!(first.prepare_packs().unwrap(), 2);
    drop(first);
    let moved = test_dir("checked-once-moved");
    copy_tree(&root, &moved.0.join("library"));
    let copy = moved.0.join("library");
    assert!(stamped(&copy, "maths-01"));
    damage_shards(&copy.join("snapshots/maths-01"));
    settle(&copy.join("snapshots"));
    assert_eq!(library(&moved.0).prepare_packs().unwrap(), 1);
    // The original still opens.
    assert_eq!(library(&dir.0).prepare_packs().unwrap(), 2);

    // Removing a pack removes its stamp.
    let second = library(&dir.0);
    second.remove_pack("maths-01".into()).unwrap();
    assert!(!stamped(&root, "maths-01"));
    assert!(stamped(&root, "maths-02"));
}
