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
        dir.join("out.wpack").as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("run `wiki-pack import` first"), "{err}");
    assert!(!dir.join("out.wpack").exists());

    fs::write(&def, br#"{"schema": 1, "pack_id": "x"}"#).unwrap();
    let (ok, _, err) = wiki_pack(&[
        "build".as_ref(),
        def.as_os_str(),
        dir.as_os_str(),
        dir.join("tree").as_os_str(),
        dir.join("out.wpack").as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("not valid JSON"), "{err}");
    fs::remove_dir_all(dir).unwrap();
}
