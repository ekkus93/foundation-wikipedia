//! REM-009.1: process-kill boundaries for the current v2 [`Library`].
//!
//! The test binary re-executes itself as a child that repeats one library
//! operation (install and remove, supersede, restore, save and remove a
//! saved article, migrate old saves, rebuild search). The parent kills it (SIGKILL;
//! TerminateProcess on Windows) at staggered points, then reopens the library as an app would at launch
//! and checks what a reader sees: every pack the library lists is whole and
//! readable or explicitly unavailable, every saved article reads, search
//! answers, and no staging, pending or orphaned file survives the reopen.
//!
//! These replace nothing: `tests/pack_install_kill_harness.rs` and
//! `tests/activation_kill_harness.rs` exercise the retired v1 snapshot
//! store. This exercises abrupt process death only, NOT power loss.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::*;
use crate::library::{PackState, SearchHealth, SAVED_OBJECTS_DIR};

const MODE_ENV: &str = "WIKI_LIBRARY_KILL_MODE";
const BASE_ENV: &str = "WIKI_LIBRARY_KILL_BASE";
const READY_ENV: &str = "WIKI_LIBRARY_KILL_READY";
const STEP_ENV: &str = "WIKI_LIBRARY_KILL_STEP";
const KILLS: u64 = 12;
const PACKS: u64 = 400;
const OLD_SAVES: u64 = 800;
const SAVED_PAGES: u64 = 16;

fn announce(done: &mut bool) {
    if !*done {
        std::fs::write(std::env::var(READY_ENV).unwrap(), b"ready").unwrap();
        *done = true;
    }
}

fn idle() -> ! {
    // Done: wait to be killed rather than exiting successfully.
    loop {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn numbered_pack(n: u64) -> ArticlePack {
    ArticlePack::new(
        leak(format!("enwiki/kill/{n:04}")),
        vec![(
            article(
                1000 + n,
                &format!("Kill {n}"),
                1,
                &format!("harness article {n}"),
            ),
            vec![],
        )],
    )
}

pub(super) const OFFICIAL_FAMILY: &str = "enwiki/kill/kepler";
const CUSTOM_FAMILY: &str = "enwiki/kill/notes";

/// Version `version` of one family: official (signed with the test key),
/// whose newer version retires the older, or custom, which replaces only
/// what the caller names.
pub(super) fn kepler(lineage: &'static str, version: u64) -> Vec<u8> {
    let mut pack = ArticlePack::new(
        lineage,
        vec![(
            article(
                7,
                "Kepler",
                100 + version,
                &format!("Kepler version {version}"),
            ),
            vec![],
        )],
    );
    pack.version = version;
    if lineage != OFFICIAL_FAMILY {
        return pack.bytes();
    }
    pack.origin = official();
    let (manifest, contents) = pack.parts();
    let signature = sign(&manifest, &SECRET).unwrap();
    let mut bytes = Vec::new();
    write_pack(&mut bytes, &manifest, &[signature], |object, writer| {
        writer.write_all(&contents.iter().find(|(p, _)| *p == object.path).unwrap().1)
    })
    .unwrap();
    bytes
}

pub(super) fn family(library: &Library, lineage: &str) -> Vec<crate::library::InstalledPack> {
    library
        .packs()
        .unwrap()
        .into_iter()
        .filter(|pack| pack.lineage == lineage)
        .collect()
}

fn restorable() -> ArticlePack {
    ArticlePack::new(
        "enwiki/kill/restore",
        vec![
            (
                article(21, "Orbit", 5, "An orbit is a curved path."),
                vec![],
            ),
            (
                article(22, "Apsis", 6, "An apsis is an extreme point."),
                vec![],
            ),
        ],
    )
}

fn pool() -> Vec<Vec<u8>> {
    (0..6).map(|n| png(4 + n, n as u8)).collect()
}

fn saved_page(n: u64) -> Article {
    let pool = pool();
    let page = n % SAVED_PAGES + 1;
    let images = [
        &pool[(n % 6) as usize][..],
        &pool[((n + 1) % 6) as usize][..],
    ];
    saved_with(page, &format!("Saved {page}"), 1000 + n, &images)
}

pub(super) fn old_page(page: u64) -> Article {
    let pool = pool();
    let images = [
        &pool[(page % 6) as usize][..],
        &pool[((page + 1) % 6) as usize][..],
    ];
    saved_with(page, &format!("Old {page}"), 10 + page, &images)
}

pub(super) fn downloads(base: &Path) -> PathBuf {
    let dir = base.join("downloads");
    std::fs::create_dir_all(&dir).unwrap();
    for bytes in pool() {
        std::fs::write(dir.join(sha(&bytes)), &bytes).unwrap();
    }
    dir
}

/// Child entry point: a no-op in ordinary test runs.
#[test]
fn kill_child() {
    let Ok(mode) = std::env::var(MODE_ENV) else {
        return;
    };
    let base = PathBuf::from(std::env::var(BASE_ENV).unwrap());
    let root = base.join("root");
    let mut ready = false;
    match mode.as_str() {
        "install" => {
            let library = open(&root);
            for n in 0..PACKS {
                match install(&library, &numbered_pack(n).bytes()) {
                    Ok(_) => {}
                    // Installed by an earlier, killed child: not progress.
                    Err(LibraryError::AlreadyInstalled) => continue,
                    Err(error) => panic!("install {n}: {error}"),
                }
                if n % 3 == 2 {
                    let lineage = format!("enwiki/kill/{:04}", n - 1);
                    if let Some(pack) = library
                        .packs()
                        .unwrap()
                        .into_iter()
                        .find(|pack| pack.lineage == lineage)
                    {
                        library.remove(&pack.digest).unwrap();
                    }
                }
                announce(&mut ready);
            }
        }
        "supersede" | "replace" => {
            let lineage = if mode == "supersede" {
                OFFICIAL_FAMILY
            } else {
                CUSTOM_FAMILY
            };
            let library = open(&root);
            for version in 1..=PACKS {
                let installed = family(&library, lineage);
                if installed.iter().any(|pack| pack.version >= version) {
                    // An earlier, killed child got this far.
                    continue;
                }
                // A custom pack replaces only what is named.
                let named: Vec<String> = if lineage == CUSTOM_FAMILY {
                    installed.into_iter().map(|pack| pack.digest).collect()
                } else {
                    Vec::new()
                };
                library
                    .install_replacing(&kepler(lineage, version)[..], u64::MAX, &named, |_| true)
                    .unwrap_or_else(|error| panic!("version {version}: {error}"));
                announce(&mut ready);
            }
        }
        "restore" => {
            let library = open(&root);
            let bytes = restorable().bytes();
            loop {
                let digest = library.packs().unwrap()[0].digest.clone();
                let file = root.join("packs").join(format!("{digest}.wpack"));
                match std::fs::remove_file(&file) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => panic!("{error}"),
                }
                library.verify_files().unwrap();
                install(&library, &bytes).unwrap();
                announce(&mut ready);
            }
        }
        "saved" => {
            let library = open(&root);
            let dir = downloads(&base);
            for n in 0.. {
                library.save_article(&saved_page(n), &dir, n).unwrap();
                if n % 5 == 4 {
                    library
                        .remove_saved_article(&key((n * 7) % SAVED_PAGES + 1))
                        .unwrap();
                }
                announce(&mut ready);
            }
        }
        "migrate" => {
            let data = base.join("data");
            let library = open(&data.join("library"));
            library.use_old_saves(&data);
            library
                .migrate_saved(&|| false, &mut |_| announce(&mut ready))
                .unwrap();
            announce(&mut ready);
        }
        "migrate-step" => {
            let data = base.join("data");
            let library = open(&data.join("library"));
            library.use_old_saves(&data);
            crate::fault::arm_kill(std::env::var(STEP_ENV).unwrap().parse().unwrap());
            library.migrate_saved(&|| false, &mut |_| {}).unwrap();
            // Reached only when the migration has fewer steps than that.
            return;
        }
        "rebuild" => {
            let library = open(&root);
            loop {
                library.rebuild_search(&|| false, &|_, _| {}).unwrap();
                announce(&mut ready);
            }
        }
        other => panic!("unknown mode {other}"),
    }
    idle()
}

/// Run `KILLS` children in `mode`, killing each at a staggered point after
/// it first made progress, and `audit` the library after each.
fn kill_loop(mode: &str, base: &Path, mut audit: impl FnMut(u64)) {
    let exe = std::env::current_exe().unwrap();
    for kill in 0..KILLS {
        let ready = base.join(format!("ready-{kill}"));
        let mut child = Command::new(&exe)
            .args([
                "--exact",
                "library::tests::kill::kill_child",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(MODE_ENV, mode)
            .env(BASE_ENV, base)
            .env(READY_ENV, &ready)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(120);
        while !ready.exists() {
            if let Some(status) = child.try_wait().unwrap() {
                let mut stderr = String::new();
                use std::io::Read as _;
                child
                    .stderr
                    .take()
                    .unwrap()
                    .read_to_string(&mut stderr)
                    .unwrap();
                panic!("{mode} child exited before progress (kill {kill}): {status}\n{stderr}");
            }
            assert!(Instant::now() < deadline, "{mode} child made no progress");
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_micros(700 * (kill % 8) + 137 * kill));
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
        // The child is dead: the parent may now hold the library.
        audit(kill);
    }
}

fn base(name: &str) -> PathBuf {
    let base = temp_root(&format!("kill-{name}"));
    std::fs::create_dir_all(base.join("root")).unwrap();
    base
}

/// What every reopen must leave: no staging and, for the saved store, no
/// pending or released file and no file that no stored object owns. Once
/// no old saves remain to move in, every stored object has its file.
pub(super) fn assert_settled(library: &Library, root: &Path) {
    assert_eq!(files_in(&root.join("incoming")), Vec::<String>::new());
    let conn = super::super::lock(&library.conn);
    let pending: i64 = conn
        .query_row("SELECT count(*) FROM saved_files", [], |row| row.get(0))
        .unwrap();
    assert_eq!(pending, 0, "saved files left unsettled");
    let owned: std::collections::BTreeSet<String> = conn
        .prepare("SELECT sha256 FROM saved_objects")
        .unwrap()
        .query_map([], |row| row.get::<_, Vec<u8>>(0))
        .unwrap()
        .map(|sha| wiki_pack_format::signature::hex(&sha.unwrap()))
        .collect();
    drop(conn);
    let mut stored = std::collections::BTreeSet::new();
    for prefix in std::fs::read_dir(root.join(SAVED_OBJECTS_DIR)).unwrap() {
        for file in std::fs::read_dir(prefix.unwrap().path()).unwrap() {
            stored.insert(file.unwrap().file_name().to_string_lossy().into_owned());
        }
    }
    let orphans: Vec<_> = stored.difference(&owned).collect();
    assert!(
        orphans.is_empty(),
        "saved-objects holds orphans: {orphans:?}"
    );
    if !library.old_saves_remain().unwrap() {
        assert_eq!(stored, owned, "stored objects lack their files");
    }
}

#[test]
fn a_killed_install_or_removal_leaves_only_whole_readable_packs() {
    if std::env::var_os(MODE_ENV).is_some() {
        return;
    }
    let base = base("install");
    let root = base.join("root");
    let mut most = 0;
    kill_loop("install", &base, |kill| {
        let library = open(&root);
        let packs = library.packs().unwrap();
        for pack in &packs {
            assert_eq!(pack.state, PackState::Ready, "kill {kill}: {pack:?}");
            let n: u64 = pack.lineage.rsplit('/').next().unwrap().parse().unwrap();
            let article = library.article("enwiki", 1000 + n).unwrap().unwrap();
            assert_eq!(article.title, format!("Kill {n}"));
        }
        // One file per listed pack, nothing else.
        let mut files = files_in(&root.join("packs"));
        files.retain(|name| name.ends_with(".wpack"));
        assert_eq!(files.len(), packs.len(), "kill {kill}: stray pack files");
        assert_eq!(library.search_health(), SearchHealth::Ready);
        assert_settled(&library, &root);
        most = most.max(packs.len());
    });
    assert!(most > 0);
    let _ = std::fs::remove_dir_all(&base);
}

/// After any kill, exactly one version of the family is listed and read:
/// the publish and the retirement of the older version never leave two, or
/// none, once the library reopens.
fn supersede_harness(mode: &str, lineage: &'static str) {
    let base = base(mode);
    let root = base.join("root");
    let mut last = 0;
    kill_loop(mode, &base, |kill| {
        let library = open(&root);
        let packs = family(&library, lineage);
        assert_eq!(packs.len(), 1, "kill {kill}: {packs:?}");
        assert_eq!(packs[0].state, PackState::Ready);
        assert_eq!(files_in(&root.join("packs")).len(), 1, "kill {kill}");
        let version = packs[0].version;
        assert!(version >= last, "kill {kill}: went back to {version}");
        last = version;
        let article = library.article("enwiki", 7).unwrap().unwrap();
        assert_eq!(article.revision.revision_id, 100 + version);
        assert_eq!(search_titles(&library, "Kepler"), vec!["Kepler"]);
        assert_eq!(library.search_health(), SearchHealth::Ready);
        assert_settled(&library, &root);
    });
    assert!(last > 0);
    eprintln!("{mode} harness: version {last} of {PACKS} when the kills ended");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_killed_official_supersede_leaves_exactly_one_readable_version() {
    if std::env::var_os(MODE_ENV).is_none() {
        supersede_harness("supersede", OFFICIAL_FAMILY);
    }
}

#[test]
fn a_killed_custom_replacement_leaves_exactly_one_readable_version() {
    if std::env::var_os(MODE_ENV).is_none() {
        supersede_harness("replace", CUSTOM_FAMILY);
    }
}

#[test]
fn a_killed_restore_leaves_the_pack_ready_or_missing_never_damaged() {
    if std::env::var_os(MODE_ENV).is_some() {
        return;
    }
    let base = base("restore");
    let root = base.join("root");
    install(&open(&root), &restorable().bytes()).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    kill_loop("restore", &base, |kill| {
        let library = open(&root);
        let packs = library.packs().unwrap();
        assert_eq!(packs.len(), 1, "kill {kill}: {packs:?}");
        let file = root
            .join("packs")
            .join(format!("{}.wpack", packs[0].digest));
        match packs[0].state {
            PackState::Ready => {
                assert!(file.is_file());
                assert_eq!(
                    library.article("enwiki", 21).unwrap().unwrap().title,
                    "Orbit"
                );
                assert_eq!(search_titles(&library, "apsis"), vec!["Apsis"]);
                assert_eq!(library.search_health(), SearchHealth::Ready);
            }
            PackState::Missing => {
                assert!(!file.exists());
                assert_eq!(library.article("enwiki", 21).unwrap(), None);
                assert!(search_titles(&library, "apsis").is_empty());
            }
            other => panic!("kill {kill}: restore left the pack {other:?}"),
        }
        seen.insert(format!("{:?}", packs[0].state));
        assert_settled(&library, &root);
    });
    // Restoring with its file in place again works after any kill.
    let library = open(&root);
    library.verify_files().unwrap();
    if library.packs().unwrap()[0].state == PackState::Missing {
        install(&library, &restorable().bytes()).unwrap();
    }
    assert_eq!(library.packs().unwrap()[0].state, PackState::Ready);
    eprintln!("restore harness: states seen after kills {seen:?}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_killed_save_or_removal_leaves_every_listed_save_readable_and_no_orphans() {
    if std::env::var_os(MODE_ENV).is_some() {
        return;
    }
    let base = base("saved");
    let root = base.join("root");
    let mut most = 0;
    kill_loop("saved", &base, |kill| {
        let library = open(&root);
        let saved = library.saved_articles().unwrap();
        for entry in &saved {
            let article = library
                .open_saved_article(&entry.key())
                .unwrap()
                .unwrap_or_else(|| panic!("kill {kill}: listed save {entry:?} does not read"));
            assert_eq!(article.revision.revision_id, entry.revision_id);
            for media in &article.media {
                let sha = media.sha256.as_ref().unwrap();
                assert!(
                    library.image(sha).unwrap().is_some(),
                    "kill {kill}: image of {entry:?} missing"
                );
            }
        }
        assert_settled(&library, &root);
        most = most.max(saved.len());
    });
    assert!(most > 0);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_killed_migration_keeps_every_save_readable_and_finishes_later() {
    if std::env::var_os(MODE_ENV).is_some() {
        return;
    }
    let base = base("migrate");
    let data = base.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let root = data.join("library");
    let dir = downloads(&base);
    for page in 1..=OLD_SAVES {
        crate::saved_articles::save_article(&data, &old_page(page), &dir, page).unwrap();
    }
    let check = |library: &Library, kill: u64| -> u64 {
        let mut moved = 0;
        for page in 1..=OLD_SAVES {
            let expected = old_page(page);
            let read = if library.saved_article(&key(page)).unwrap().is_some() {
                moved += 1;
                for media in &expected.media {
                    let sha = media.sha256.as_ref().unwrap();
                    assert!(
                        library.image(sha).unwrap().is_some(),
                        "kill {kill}: page {page}"
                    );
                }
                library.open_saved_article(&key(page)).unwrap()
            } else {
                crate::saved_articles::open_saved_article(&data, &key(page)).unwrap()
            };
            assert_eq!(
                read,
                Some(expected),
                "kill {kill}: page {page} does not read"
            );
        }
        moved
    };
    let mut moved_after_kills = 0;
    let mut partial = 0;
    kill_loop("migrate", &base, |kill| {
        let library = open(&root);
        library.use_old_saves(&data);
        let moved = check(&library, kill);
        assert!(moved >= moved_after_kills, "kill {kill}: saves moved back");
        moved_after_kills = moved;
        partial += u64::from(moved < OLD_SAVES);
        assert_settled(&library, &root);
    });
    // At least one kill landed with the migration unfinished.
    assert!(partial > 0, "every kill came after the migration finished");
    let library = open(&root);
    library.use_old_saves(&data);
    let outcome = library.migrate_saved(&|| false, &mut |_| {}).unwrap();
    assert!(outcome.damaged.is_empty() && !outcome.remaining);
    assert_eq!(check(&library, KILLS), OLD_SAVES);
    assert!(!library.old_saves_remain().unwrap());
    assert_settled(&library, &root);
    eprintln!(
        "migration harness: {partial} of {KILLS} kills mid-migration; \
         {moved_after_kills} of {OLD_SAVES} moved when the kills ended"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_killed_search_rebuild_keeps_the_published_index_answering() {
    if std::env::var_os(MODE_ENV).is_some() {
        return;
    }
    let base = base("rebuild");
    let root = base.join("root");
    let expected = answers(&mixed_library(&root));
    kill_loop("rebuild", &base, |kill| {
        let library = open(&root);
        assert_eq!(
            library.check_search(true),
            SearchHealth::Ready,
            "kill {kill}"
        );
        assert_eq!(answers(&library), expected, "kill {kill}");
        assert_settled(&library, &root);
    });
    let _ = std::fs::remove_dir_all(&base);
}

/// REM-008.4: the process dies before each write, sync, rename, commit and
/// removal the migration makes, one run per step (the harness above kills
/// at whatever step the timing lands on). Three saves sharing images are
/// one batch, so every kind of step is reached.
#[test]
fn a_migration_killed_before_each_step_keeps_every_save_and_finishes_later() {
    if std::env::var_os(MODE_ENV).is_some() {
        return;
    }
    const SAVES: u64 = 3;
    let exe = std::env::current_exe().unwrap();
    let mut kills = 0;
    let mut finished = false;
    for step in 0..500 {
        let base = base("migrate-step");
        let data = base.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let root = data.join("library");
        let dir = downloads(&base);
        for page in 1..=SAVES {
            crate::saved_articles::save_article(&data, &old_page(page), &dir, page).unwrap();
        }
        let status = Command::new(&exe)
            .args([
                "--exact",
                "library::tests::kill::kill_child",
                "--test-threads=1",
            ])
            .env(MODE_ENV, "migrate-step")
            .env(BASE_ENV, &base)
            .env(STEP_ENV, step.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        let library = open(&root);
        library.use_old_saves(&data);
        let check = |library: &Library| {
            for page in 1..=SAVES {
                let expected = old_page(page);
                let read = if library.saved_article(&key(page)).unwrap().is_some() {
                    for media in &expected.media {
                        let sha = media.sha256.as_ref().unwrap();
                        assert!(
                            library.image(sha).unwrap().is_some(),
                            "step {step}: page {page} lost an image"
                        );
                    }
                    library.open_saved_article(&key(page)).unwrap()
                } else {
                    crate::saved_articles::open_saved_article(&data, &key(page)).unwrap()
                };
                assert_eq!(read, Some(expected), "step {step}: page {page}");
            }
        };
        check(&library);
        assert_settled(&library, &root);
        let outcome = library.migrate_saved(&|| false, &mut |_| {}).unwrap();
        assert!(outcome.damaged.is_empty(), "step {step}: {outcome:?}");
        assert!(!library.old_saves_remain().unwrap(), "step {step}");
        check(&library);
        assert_settled(&library, &root);
        drop(library);
        let _ = std::fs::remove_dir_all(&base);
        if status.success() {
            finished = true;
            break;
        }
        kills += 1;
    }
    assert!(finished, "the migration never ran to its end");
    assert!(kills >= 10, "only {kills} steps");
    eprintln!("migration step kills: {kills}");
}
