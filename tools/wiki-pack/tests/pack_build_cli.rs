//! PACK-004: `wiki-pack import` checks a downloaded dump member against the
//! definition before the build may read it; `wiki-pack build` refuses to
//! start without it. (The build itself is tested in `wiki-pack-builder`
//! with replayed Wikipedia responses.)

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "wiki-pack-build-cli-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

const MEMBER: &str = "simplewiki-20261101-pages-articles-multistream.xml.bz2";

fn definition(dir: &Path, member_sha256: &str) -> PathBuf {
    let path = dir.join("definition.json");
    let json = serde_json::json!({
        "schema": 1,
        "definition_id": "physics-start",
        "pack_id": "physics-start",
        "name": "Physics, a start",
        "project": "simplewiki",
        "language": "en",
        "source": {
            "generation": "2026-11-01",
            "inventory_sha256": "ab".repeat(32),
            "member": MEMBER,
            "member_sha256": member_sha256,
        },
        "include": ["Tide", "Light"],
    });
    fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();
    path
}

fn wiki_pack(args: &[&std::ffi::OsStr]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_wiki-pack"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn import_copies_only_the_member_the_definition_names() {
    let dir = scratch("import");
    let downloaded = dir.join("download.bin");
    fs::write(&downloaded, b"pretend dump member").unwrap();
    let digest = format!("{:x}", Sha256::digest(b"pretend dump member"));
    let sources = dir.join("sources");

    // A different file is refused and nothing is left behind.
    let wrong = definition(&dir, &"0".repeat(64));
    let (ok, _, err) = wiki_pack(&[
        "import".as_ref(),
        wrong.as_os_str(),
        downloaded.as_os_str(),
        sources.as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("does not match"), "{err}");
    assert_eq!(fs::read_dir(&sources).unwrap().count(), 0);

    let right = definition(&dir, &digest);
    let (ok, out, err) = wiki_pack(&[
        "import".as_ref(),
        right.as_os_str(),
        downloaded.as_os_str(),
        sources.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(out.contains("SHA-256 checked"), "{out}");
    assert_eq!(
        fs::read(sources.join(MEMBER)).unwrap(),
        b"pretend dump member"
    );

    // Importing again does not overwrite it.
    let (ok, _, err) = wiki_pack(&[
        "import".as_ref(),
        right.as_os_str(),
        downloaded.as_os_str(),
        sources.as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("already exists"), "{err}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn build_needs_a_valid_definition_and_its_imported_member() {
    let dir = scratch("build");
    let def = definition(&dir, &"0".repeat(64));
    let (ok, _, err) = wiki_pack(&[
        "build".as_ref(),
        def.as_os_str(),
        dir.join("sources").as_os_str(),
        dir.join("tree").as_os_str(),
        dir.join("out").as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("run `wiki-pack import` first"), "{err}");
    assert!(!dir.join("out").exists());

    fs::write(&def, br#"{"schema": 1, "pack_id": "x"}"#).unwrap();
    let (ok, _, err) = wiki_pack(&[
        "build".as_ref(),
        def.as_os_str(),
        dir.as_os_str(),
        dir.join("tree").as_os_str(),
        dir.join("out").as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("not valid JSON"), "{err}");
    fs::remove_dir_all(dir).unwrap();
}

/// PACK-006: a job's status never names an unfinished pack as installable,
/// and a job whose process died shows as interrupted and resumable.
#[test]
fn job_status_tells_an_interrupted_job_from_a_finished_one() {
    let dir = scratch("job");
    let sources = dir.join("sources");
    fs::create_dir_all(&sources).unwrap();
    fs::write(sources.join(MEMBER), b"pretend dump member").unwrap();
    let def = definition(
        &dir,
        &format!("{:x}", Sha256::digest(b"pretend dump member")),
    );
    let jobs = dir.join("jobs");
    let (ok, out, err) = wiki_pack(&[
        "job".as_ref(),
        "create".as_ref(),
        jobs.as_os_str(),
        "physics-1".as_ref(),
        def.as_os_str(),
        sources.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(out.contains("wiki-pack job run"), "{out}");
    let job = jobs.join("physics-1");

    // PACK-005: preparing reads the member once for its jobs; a member that
    // is not a real dump keeps nothing, and naming no job is an error.
    let (ok, _, err) = wiki_pack(&["job".as_ref(), "prepare".as_ref(), job.as_os_str()]);
    assert!(!ok);
    assert!(!err.is_empty());
    assert!(!job.join("resume").exists());
    let (ok, _, err) = wiki_pack(&["job".as_ref(), "prepare".as_ref()]);
    assert!(!ok);
    assert!(err.contains("expected job directories"), "{err}");

    let status = |json: bool| {
        let mut args: Vec<&std::ffi::OsStr> = vec!["job".as_ref(), "status".as_ref()];
        if json {
            args.push("--json".as_ref());
        }
        args.push(job.as_os_str());
        let (ok, out, err) = wiki_pack(&args);
        assert!(ok, "{err}");
        out
    };
    let text = status(false);
    assert!(text.contains(": queued"), "{text}");
    assert!(text.contains("nothing here is installable"), "{text}");

    // A process that died mid-build: state running, no progress for long,
    // and a half-written pack on disk under the final name.
    let record_path = job.join("job.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    record["state"] = "running".into();
    record["updated_at"] = 0.into();
    fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();
    fs::write(job.join("pack.wpack"), b"half written").unwrap();
    let text = status(false);
    assert!(
        text.contains("interrupted (run it again to resume)"),
        "{text}"
    );
    assert!(text.contains("nothing here is installable"), "{text}");
    let json: serde_json::Value = serde_json::from_str(&status(true)).unwrap();
    assert_eq!(json["interrupted"], true);
    assert_eq!(json["artifacts"], serde_json::Value::Null);
    assert_eq!(json["series_input_pack"], serde_json::Value::Null);
    assert_eq!(json["definition"]["pack_id"], "physics-start");

    let (ok, _, err) = wiki_pack(&["job".as_ref(), "cancel".as_ref(), job.as_os_str()]);
    assert!(ok, "{err}");
    assert!(job.join("cancel").exists());

    // An unknown job directory is an error, not an empty status.
    let (ok, _, _) = wiki_pack(&[
        "job".as_ref(),
        "status".as_ref(),
        dir.join("nope").as_os_str(),
    ]);
    assert!(!ok);
    fs::remove_dir_all(dir).unwrap();
}

/// PUI-001: the CLI sees the workspace the desktop Pack Builder shows.
#[test]
fn the_workspace_lists_what_was_imported_and_saved() {
    let dir = scratch("workspace");
    let member = b"stand-in member for the workspace".to_vec();
    let sha = format!("{:x}", Sha256::digest(&member));
    let definition = definition(&dir, &sha);
    let downloaded = dir.join("downloaded.xml.bz2");
    fs::write(&downloaded, &member).unwrap();
    let root = dir.join("workspace");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_wiki-pack"))
            .arg("workspace")
            .arg(&root)
            .args(args)
            .output()
            .unwrap()
    };
    let added = run(&["add-definition", definition.to_str().unwrap()]);
    assert!(added.status.success(), "{added:?}");
    let imported = run(&[
        "import",
        definition.to_str().unwrap(),
        downloaded.to_str().unwrap(),
    ]);
    assert!(imported.status.success(), "{imported:?}");
    let verified = run(&["verify-source", "simplewiki-2026-11-01"]);
    assert!(verified.status.success(), "{verified:?}");

    let listed = run(&["list", "--json"]);
    assert!(listed.status.success(), "{listed:?}");
    let json: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    assert_eq!(json["sources"][0]["id"], "simplewiki-2026-11-01");
    assert_eq!(json["sources"][0]["present"], true);
    assert_eq!(
        json["definitions"][0]["definition"]["definition_id"],
        "physics-start"
    );
    assert_eq!(json["definitions"][0]["source_imported"], true);
    assert_eq!(json["jobs"].as_array().unwrap().len(), 0);
    let text = run(&["list"]);
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.contains("physics-start \"Physics, a start\""),
        "{text}"
    );

    // A changed member fails verification.
    fs::write(
        root.join("sources/simplewiki-2026-11-01").join(MEMBER),
        b"tampered!",
    )
    .unwrap();
    assert!(!run(&["verify-source", "simplewiki-2026-11-01"])
        .status
        .success());
    assert!(!run(&["frobnicate"]).status.success());
    let _ = fs::remove_dir_all(&dir);
}

/// PACK-002: a definition that chooses articles by category imports the
/// generation's five category tables with its member, all or nothing.
#[test]
fn import_of_a_category_definition_checks_its_tables_too() {
    let dir = scratch("import-tables");
    let downloaded = dir.join("download.bin");
    fs::write(&downloaded, b"pretend dump member").unwrap();
    let tables_dir = dir.join("tables");
    fs::create_dir(&tables_dir).unwrap();
    let names = [
        "page",
        "linktarget",
        "categorylinks",
        "redirect",
        "page_props",
    ];
    let mut pinned = serde_json::Map::new();
    for name in names {
        let bytes = format!("pretend {name} table");
        fs::write(
            tables_dir.join(format!("simplewiki-20261101-{name}.sql.gz")),
            &bytes,
        )
        .unwrap();
        pinned.insert(
            name.into(),
            format!("{:x}", Sha256::digest(bytes.as_bytes())).into(),
        );
    }
    let write = |pinned: &serde_json::Map<String, serde_json::Value>| {
        let path = definition(
            &dir,
            &format!("{:x}", Sha256::digest(b"pretend dump member")),
        );
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        json["categories"] = serde_json::json!({
            "roots": ["Category:Physics"], "depth": 1, "page_limit": 100, "tables": pinned,
        });
        fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        path
    };
    let sources = dir.join("sources");

    // Without the tables directory, nothing is imported.
    let right = write(&pinned);
    let (ok, _, err) = wiki_pack(&[
        "import".as_ref(),
        right.as_os_str(),
        downloaded.as_os_str(),
        sources.as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("five .sql.gz tables"), "{err}");

    // One table that is not the pinned one: nothing is left behind.
    let mut wrong = pinned.clone();
    wrong.insert("redirect".into(), "0".repeat(64).into());
    let wrong = write(&wrong);
    let (ok, _, err) = wiki_pack(&[
        "import".as_ref(),
        wrong.as_os_str(),
        downloaded.as_os_str(),
        sources.as_os_str(),
        tables_dir.as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("redirect.sql.gz: SHA-256"), "{err}");
    assert_eq!(fs::read_dir(&sources).unwrap().count(), 0);

    let right = write(&pinned);
    let (ok, out, err) = wiki_pack(&[
        "import".as_ref(),
        right.as_os_str(),
        downloaded.as_os_str(),
        sources.as_os_str(),
        tables_dir.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(out.contains("and its 5 category tables"), "{out}");
    assert_eq!(fs::read_dir(&sources).unwrap().count(), 6);
    fs::remove_dir_all(dir).unwrap();
}

/// PUI-005: `wiki-pack workspace` offers the desktop Pack Builder's build
/// actions through the same `Workspace` calls, with the same numbers and
/// the same error text. (Running a build needs the network; the build
/// paths' identical output is tested in `wiki-pack-builder`.)
#[test]
fn the_workspace_cli_estimates_builds_and_fails_as_the_app_does() {
    use wiki_pack_builder::workspace::Workspace;
    let dir = scratch("workspace-parity");
    let member = b"stand-in member for parity".to_vec();
    let sha = format!("{:x}", Sha256::digest(&member));
    let definition = definition(&dir, &sha);
    let downloaded = dir.join("downloaded.xml.bz2");
    fs::write(&downloaded, &member).unwrap();
    let root = dir.join("workspace");
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_wiki-pack"))
            .arg("workspace")
            .arg(&root)
            .args(args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let library = || Workspace::open(&root).unwrap();
    assert!(run(&["add-definition", definition.to_str().unwrap()]).0);

    // Before the source is imported, both refuse with the same words.
    let (ok, _, err) = run(&["build", "physics-start"]);
    assert!(!ok);
    let expected = library()
        .create_job("physics-start")
        .unwrap_err()
        .to_string();
    // (A note on maps may come first.)
    assert_eq!(err.trim().lines().last(), Some(expected.as_str()), "{err}");
    let (ok, _, err) = run(&["estimate", "no-such-definition"]);
    assert!(!ok);
    assert_eq!(
        err.trim(),
        library()
            .definition("no-such-definition")
            .unwrap_err()
            .to_string()
    );

    assert!(
        run(&[
            "import",
            definition.to_str().unwrap(),
            downloaded.to_str().unwrap()
        ])
        .0
    );

    // The estimate is the app's, field for field.
    let (ok, out, err) = run(&["estimate", "--json", "physics-start"]);
    assert!(ok, "{err}");
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    let saved = library().definition("physics-start").unwrap();
    let estimate = library().estimate(&saved, 2).unwrap();
    assert_eq!(json["estimate"], serde_json::to_value(&estimate).unwrap());
    assert_eq!(json["estimate"]["articles"], 2);
    assert_eq!(json["estimate"]["download_bytes"], serde_json::Value::Null);
    let (ok, out, _) = run(&["estimate", "physics-start"]);
    assert!(
        ok && out.contains("2 articles counted") && out.contains("not known yet"),
        "{out}"
    );

    // Jobs: unknown IDs, cancel, log and export say what the app says.
    for command in [
        &["cancel", "nope"][..],
        &["log", "nope"],
        &["export", "nope", "x.wpack"],
    ] {
        let (ok, _, err) = run(command);
        assert!(!ok);
        assert_eq!(err.trim(), library().job("nope").err().unwrap().to_string());
    }
    let job_id = library().create_job("physics-start").unwrap();
    assert_eq!(job_id, "physics-start-1");
    let (ok, out, _) = run(&["cancel", &job_id]);
    assert!(ok, "{out}");
    let (ok, out, _) = run(&["log", &job_id]);
    assert!(ok && out.contains("\"cancel requested\""), "{out}");
    let (ok, _, err) = run(&["export", &job_id, dir.join("p-export").to_str().unwrap()]);
    assert!(!ok);
    assert_eq!(
        err.trim(),
        library()
            .export_job(&job_id, &dir.join("p-export"))
            .unwrap_err()
            .to_string()
    );
    assert!(!dir.join("p-export").exists());
    let listed = library().jobs().unwrap();
    assert_eq!(listed[0].job_id, job_id);
    assert_eq!(
        listed[0].state,
        Some(wiki_pack_builder::build_job::JobState::Cancelled)
    );
    let _ = fs::remove_dir_all(&dir);
}

/// UPD-003: `wiki-pack workspace rebase` pins a saved definition to a newer
/// dump only through that generation's checksum list, keeps the
/// selection, and says what it did; `compare` refuses jobs without packs
/// with the app's words.
#[test]
fn the_workspace_cli_rebases_a_definition_onto_a_newer_dump() {
    use wiki_pack_builder::workspace::Workspace;
    let dir = scratch("workspace-rebase");
    let definition = definition(&dir, &"cd".repeat(32));
    let root = dir.join("workspace");
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_wiki-pack"))
            .arg("workspace")
            .arg(&root)
            .args(args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    assert!(run(&["add-definition", definition.to_str().unwrap()]).0);
    let member = "simplewiki-2026-12-01-p1p1300000.xml.bz2";
    let list = format!("{}  {member}\n", "ef".repeat(32));
    let inventory = dir.join("SHA256SUMS");
    fs::write(&inventory, &list).unwrap();
    let digest = format!("{:x}", Sha256::digest(list.as_bytes()));
    let inventory = inventory.to_str().unwrap();

    // A wrong digest, a missing list or an unknown option changes nothing.
    let (ok, _, err) = run(&[
        "rebase",
        "physics-start",
        "2026-12-01",
        &"0".repeat(64),
        "--inventory",
        inventory,
    ]);
    assert!(!ok && err.contains("does not check out"), "{err}");
    let (ok, _, err) = run(&["rebase", "physics-start", "2026-12-01", &digest]);
    assert!(!ok && err.contains("--inventory"), "{err}");
    // Both sources at once is refused, whatever the order of the options.
    let (ok, _, err) = run(&[
        "rebase",
        "physics-start",
        "2026-12-01",
        &digest,
        "--fetch",
        "--inventory",
        inventory,
    ]);
    assert!(!ok && err.contains("either --inventory"), "{err}");
    let (ok, _, _) = run(&[
        "rebase",
        "physics-start",
        "2026-12-01",
        &digest,
        "--inventory",
        inventory,
        "--x",
        "y",
    ]);
    assert!(!ok);
    let saved = || {
        Workspace::open(&root)
            .unwrap()
            .definition("physics-start")
            .unwrap()
    };
    assert_eq!(saved().source.generation, "2026-11-01");

    let (ok, out, err) = run(&[
        "rebase",
        "physics-start",
        "2026-12-01",
        &digest,
        "--inventory",
        inventory,
    ]);
    assert!(ok, "{err}");
    assert!(out.contains("builds as physics-start-20261201"), "{out}");
    let rebased = saved();
    assert_eq!(rebased.source.member, member);
    assert_eq!(rebased.source.member_sha256, "ef".repeat(32));
    assert_eq!(rebased.include, ["Tide", "Light"]);

    let (ok, _, err) = run(&["compare", "nope-1", "nope-2"]);
    assert!(!ok);
    assert_eq!(
        err.trim(),
        Workspace::open(&root)
            .unwrap()
            .compare_jobs("nope-1", "nope-2")
            .unwrap_err()
            .to_string()
    );
    let _ = fs::remove_dir_all(&dir);
}
