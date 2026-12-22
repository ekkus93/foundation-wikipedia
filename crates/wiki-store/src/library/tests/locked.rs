//! REM-009.5 (Windows): files another program holds open. An antivirus
//! scanner, indexer or backup tool can open a file without sharing delete
//! access, and Windows then refuses to remove or replace it until it is
//! closed. The library must stay usable and finish the work later. Unix
//! removes an open file, so there is nothing to test there.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use super::*;

/// Hold `path` open letting others read it, but not write or delete it.
fn hold(path: &Path) -> File {
    const FILE_SHARE_READ: u32 = 1;
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .unwrap()
}

fn pack_file(root: &Path, digest: &str) -> PathBuf {
    root.join("packs").join(format!("{digest}.wpack"))
}

#[test]
fn a_leftover_another_program_holds_does_not_stop_the_library_opening() {
    let root = temp_root("locked-leftovers");
    let library = open(&root);
    install(&library, &biology().bytes()).unwrap();
    drop(library);
    let stray = pack_file(&root, &"0".repeat(64));
    let part = root.join("incoming").join("1-1.part");
    std::fs::write(&stray, b"stray").unwrap();
    std::fs::write(&part, b"part").unwrap();
    let held = (hold(&stray), hold(&part));

    let library = Library::open(&root, &keyring()).unwrap();
    assert_eq!(
        library.article("enwiki", 12).unwrap().unwrap().title,
        "Cell"
    );
    drop(library);
    assert!(stray.exists() && part.exists(), "the holds did not hold");

    drop(held);
    drop(open(&root));
    assert!(!stray.exists() && !part.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn removing_a_held_pack_is_finished_once_the_file_is_let_go() {
    let root = temp_root("locked-remove");
    let library = open(&root);
    let bytes = biology().bytes();
    let digest = install(&library, &bytes).unwrap().digest;
    let file = pack_file(&root, &digest);
    let held = hold(&file);

    library.remove(&digest).unwrap();
    assert!(library.packs().unwrap().is_empty());
    assert_eq!(library.article("enwiki", 12).unwrap(), None);
    assert!(file.exists(), "the hold did not hold");

    // Importing it again while the old file is held fails cleanly or
    // succeeds; either way nothing is left half installed.
    let again = install(&library, &bytes);
    let listed = library.packs().unwrap();
    assert_eq!(listed.len(), usize::from(again.is_ok()), "{again:?}");
    assert_eq!(files_in(&root.join("incoming")), Vec::<String>::new());

    drop(held);
    drop(library);
    let library = open(&root);
    if again.is_err() {
        assert!(!file.exists());
        install(&library, &bytes).unwrap();
    }
    assert_eq!(
        library.article("enwiki", 12).unwrap().unwrap().title,
        "Cell"
    );
    let _ = std::fs::remove_dir_all(&root);
}
