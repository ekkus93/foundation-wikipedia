use std::fs::{self, File};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use wiki_pack_builder::wiki_pack_format::container::write_container;
use wiki_pack_builder::wiki_pack_format::manifest::{Manifest, Object, Origin, FORMAT_VERSION};

/// Synthetic v2 pack metadata for `export-custom` (outside the object tree).
fn write_metadata(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("pack-metadata.json");
    let zero = "0".repeat(64);
    std::fs::write(
        &path,
        format!(
            r#"{{"source":{{"kind":"custom","snapshot_id":"fixture","manifest_sha256":"{zero}"}},"definition_sha256":"{zero}","license":{{"text_spdx":"CC-BY-SA-4.0","attribution_object":null}},"indexes":[],"counts":{{"articles":0,"redirects":0,"media":0}}}}"#
        ),
    )
    .unwrap();
    path
}

fn create_fixture_dir(mut candidate: impl FnMut() -> std::path::PathBuf) -> std::path::PathBuf {
    for _ in 0..32 {
        let path = candidate();
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("failed to create CLI fixture directory: {error}"),
        }
    }
    panic!("CLI fixture directory collisions exceeded retry budget");
}

fn fixture(official: bool) -> (std::path::PathBuf, std::path::PathBuf) {
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let parent = create_fixture_dir(|| {
        std::env::temp_dir().join(format!(
            "wiki-pack-cli-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ))
    });
    let path = parent.join("fixture.wpack");
    let manifest = Manifest {
        version: FORMAT_VERSION,
        pack_id: "physics".into(),
        project: "enwiki".into(),
        snapshot: "20261001".into(),
        origin: if official {
            Origin::Official {
                publisher: "untrusted-claim".into(),
            }
        } else {
            Origin::Custom {
                definition_id: "fixture".into(),
            }
        },
        metadata: wiki_pack_builder::wiki_pack_format::manifest::PackMetadata::synthetic_fixture(),
        objects: vec![Object {
            path: "articles/1.cbor".into(),
            sha256: "84393add8c489d33569360efd1bcb5f70ed5a22408127d241c751e5ea345eb7c".into(),
            bytes: 7,
        }],
    };
    let mut output = File::create(&path).unwrap();
    write_container(&mut output, &manifest, |_object, writer| {
        writer.write_all(b"article")
    })
    .unwrap();
    (parent, path)
}

fn invoke(command: &str, args: &[&std::ffi::OsStr]) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_wiki-pack"));
    process.arg(command);
    process.args(args);
    process.output().unwrap()
}

#[test]
fn fixture_directory_collision_retries_without_reusing_existing_directory() {
    let (parent, _) = fixture(false);
    let already_exists = parent.join("already-exists");
    fs::create_dir(&already_exists).unwrap();
    let next = parent.join("available");
    let mut candidates = [already_exists.clone(), next.clone()].into_iter();
    let created = create_fixture_dir(|| candidates.next().unwrap());
    assert_eq!(created, next);
    assert!(already_exists.is_dir());
    assert!(created.is_dir());
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn verify_and_inspect_do_not_claim_publisher_trust() {
    for official in [false, true] {
        let (parent, path) = fixture(official);
        let verified = invoke("verify", &[path.as_os_str()]);
        assert!(verified.status.success(), "{verified:?}");
        let summary = String::from_utf8(verified.stdout).unwrap();
        assert!(summary.contains("Envelope integrity verified: 1 objects, 7"));
        assert!(summary.contains("Publisher signature: NOT VERIFIED"));
        assert!(!summary.contains("Pack ID:"));
        let inspected = invoke("inspect", &[path.as_os_str()]);
        assert!(inspected.status.success(), "{inspected:?}");
        let details = String::from_utf8(inspected.stdout).unwrap();
        assert!(details.contains("Pack ID: physics"));
        assert!(details.contains("Required offline media completeness: NOT VERIFIED"));
        if official {
            assert!(details.contains("claim NOT authenticated"));
        } else {
            assert!(details.contains("Claimed origin: custom (fixture)"));
        }
        fs::remove_dir_all(parent).unwrap();
    }
}

#[test]
fn corrupt_envelope_is_not_inspected_or_reported_verified() {
    let (parent, path) = fixture(false);
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, bytes).unwrap();
    for command in ["verify", "inspect"] {
        let result = invoke(command, &[path.as_os_str()]);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8(result.stderr)
            .unwrap()
            .contains("integrity verification failed"));
    }
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn usage_errors_and_missing_input_fail_closed() {
    let (parent, path) = fixture(false);
    let help = invoke("--help", &[]);
    assert!(help.status.success());
    let extra = invoke("verify", &[path.as_os_str(), path.as_os_str()]);
    assert_eq!(extra.status.code(), Some(2));
    let missing = invoke("inspect", &[std::ffi::OsStr::new("no-such-file.wpack")]);
    assert_eq!(missing.status.code(), Some(1));
    let unknown = invoke("install", &[path.as_os_str()]);
    assert_eq!(unknown.status.code(), Some(2));
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn cli_export_custom_roundtrip_is_verified_and_never_overwrites() {
    let (parent, _) = fixture(false);
    let metadata = write_metadata(&parent);
    let source = parent.join("custom-objects");
    fs::create_dir(&source).unwrap();
    fs::create_dir(source.join("media")).unwrap();
    fs::write(source.join("article.cbor"), b"verified canonical article").unwrap();
    fs::write(source.join("media/diagram.svg"), b"<svg/>").unwrap();
    let output = parent.join("custom-output.wpack");
    let args: [&std::ffi::OsStr; 7] = [
        source.as_os_str(),
        std::ffi::OsStr::new("physics"),
        std::ffi::OsStr::new("enwiki"),
        std::ffi::OsStr::new("20261001"),
        std::ffi::OsStr::new("physics-definition"),
        metadata.as_os_str(),
        output.as_os_str(),
    ];
    let exported = invoke("export-custom", &args);
    assert!(exported.status.success(), "{exported:?}");
    let verified = invoke("verify", &[output.as_os_str()]);
    assert!(verified.status.success(), "{verified:?}");
    let inspected = invoke("inspect", &[output.as_os_str()]);
    assert!(inspected.status.success(), "{inspected:?}");
    assert!(String::from_utf8(inspected.stdout)
        .unwrap()
        .contains("Claimed origin: custom (physics-definition)"));
    // End-to-end CLI path: exported bytes must stage into the exact
    // original structured content, without publisher-trust elevation.
    let private = parent.join("roundtrip-private");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&private).unwrap();
    let stage_args: [&std::ffi::OsStr; 3] = [
        output.as_os_str(),
        private.as_os_str(),
        std::ffi::OsStr::new("roundtrip"),
    ];
    let staged = invoke("stage-unsigned", &stage_args);
    assert!(staged.status.success(), "{staged:?}");
    assert!(String::from_utf8(staged.stdout)
        .unwrap()
        .contains("pack NOT INSTALLED"));
    assert_eq!(
        fs::read(private.join("roundtrip/article.cbor")).unwrap(),
        fs::read(source.join("article.cbor")).unwrap()
    );
    assert_eq!(
        fs::read(private.join("roundtrip/media/diagram.svg")).unwrap(),
        fs::read(source.join("media/diagram.svg")).unwrap()
    );
    let original = fs::read(&output).unwrap();
    let second = invoke("export-custom", &args);
    assert_eq!(second.status.code(), Some(1));
    assert_eq!(fs::read(&output).unwrap(), original);
    assert_eq!(
        fs::read_dir(&parent)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with(".fwpack-export."))
            .count(),
        0
    );
    let inside = source.join("self.wpack");
    let forbidden: [&std::ffi::OsStr; 7] = [
        source.as_os_str(),
        std::ffi::OsStr::new("physics"),
        std::ffi::OsStr::new("enwiki"),
        std::ffi::OsStr::new("20261001"),
        std::ffi::OsStr::new("physics-definition"),
        metadata.as_os_str(),
        inside.as_os_str(),
    ];
    assert_eq!(invoke("export-custom", &forbidden).status.code(), Some(1));
    assert!(!inside.exists());
    fs::remove_dir_all(parent).unwrap();
}

#[cfg(unix)]
#[test]
fn cli_export_custom_refuses_symlinked_source() {
    use std::os::unix::fs::symlink;
    let (parent, _) = fixture(false);
    let metadata = write_metadata(&parent);
    let source = parent.join("custom-source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("article.cbor"), b"content").unwrap();
    symlink(&source, parent.join("linked-source")).unwrap();
    let output = parent.join("unsafe.wpack");
    let linked = parent.join("linked-source");
    let args: [&std::ffi::OsStr; 7] = [
        linked.as_os_str(),
        std::ffi::OsStr::new("physics"),
        std::ffi::OsStr::new("enwiki"),
        std::ffi::OsStr::new("20261001"),
        std::ffi::OsStr::new("physics"),
        metadata.as_os_str(),
        output.as_os_str(),
    ];
    let result = invoke("export-custom", &args);
    assert_eq!(result.status.code(), Some(1));
    assert!(!output.exists());
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn cli_unsigned_staging_is_private_and_never_installs_or_replaces() {
    let (parent, original) = fixture(false);
    let private = parent.join("private-stage");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&private).unwrap();
    let args: [&std::ffi::OsStr; 3] = [
        original.as_os_str(),
        private.as_os_str(),
        std::ffi::OsStr::new("candidate"),
    ];
    let accepted = invoke("stage-unsigned", &args);
    assert!(accepted.status.success(), "{accepted:?}");
    let stdout = String::from_utf8(accepted.stdout).unwrap();
    assert!(stdout.contains("Status: UNTRUSTED STAGING ONLY; pack NOT INSTALLED"));
    assert!(stdout.contains("Publisher signature: NOT VERIFIED"));
    assert_eq!(
        fs::read(private.join("candidate/articles/1.cbor")).unwrap(),
        b"article"
    );
    let retry = invoke("stage-unsigned", &args);
    assert_eq!(retry.status.code(), Some(1));
    assert_eq!(
        fs::read(private.join("candidate/articles/1.cbor")).unwrap(),
        b"article"
    );
    let mut corrupt = fs::read(&original).unwrap();
    *corrupt.last_mut().unwrap() ^= 1;
    fs::write(&original, corrupt).unwrap();
    let corrupt_args: [&std::ffi::OsStr; 3] = [
        original.as_os_str(),
        private.as_os_str(),
        std::ffi::OsStr::new("invalid"),
    ];
    assert_eq!(
        invoke("stage-unsigned", &corrupt_args).status.code(),
        Some(1)
    );
    assert!(!private.join("invalid").exists());
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn cli_staged_official_claim_is_never_trusted() {
    let (parent, original) = fixture(true);
    let private = parent.join("private-stage");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&private).unwrap();
    let args: [&std::ffi::OsStr; 3] = [
        original.as_os_str(),
        private.as_os_str(),
        std::ffi::OsStr::new("claimed"),
    ];
    let result = invoke("stage-unsigned", &args);
    assert!(result.status.success(), "{result:?}");
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.contains("claim NOT authenticated"));
    assert!(stdout.contains("pack NOT INSTALLED"));
    fs::remove_dir_all(parent).unwrap();
}
#[test]
fn cli_previews_untrusted_local_category_graph_without_building_a_pack() {
    let (parent, _) = fixture(false);
    let input = parent.join("topic.json");
    fs::write(
        &input,
        r#"{
            "snapshot_id": "enwiki-20261001",
            "roots": ["Category:Math"],
            "include": [101],
            "exclude": [3],
            "depth_limit": 1,
            "page_limit": 10,
            "categories": [
                {"name": "Category:Math", "articles": [2, 3], "children": []}
            ],
            "redirects": [{"from": 101, "to": 2}]
        }"#,
    )
    .unwrap();
    let output = invoke("preview-topic", &[input.as_os_str()]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("source publication/authenticity: NOT VERIFIED"));
    assert!(text.contains("Selected page IDs: 1"));
    assert!(text.contains("Visited categories: 1"));
    assert!(text.contains("Resolved redirect: 101 -> 2"));
    assert!(text.contains("Definition SHA-256:"));
    assert!(text.contains("Selection SHA-256:"));
    assert!(text.contains("no pack built, signed, or installed"));
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn cli_preview_rejects_duplicate_categories_and_missing_roots() {
    let (parent, _) = fixture(false);
    let input = parent.join("topic.json");
    let base = r#"{
        "snapshot_id": "enwiki-20261001",
        "roots": ["Category:Math"],
        "depth_limit": 1,
        "page_limit": 10,
        "categories": [
            {"name": "Category:Math", "articles": [2]},
            {"name": "Category:Math", "articles": [3]}
        ]
    }"#;
    fs::write(&input, base).unwrap();
    let duplicate = invoke("preview-topic", &[input.as_os_str()]);
    assert_eq!(duplicate.status.code(), Some(1));
    assert!(duplicate.stdout.is_empty());
    assert!(String::from_utf8(duplicate.stderr)
        .unwrap()
        .contains("duplicate category name"));
    fs::write(
        &input,
        base.replace(
            "Category:Math\", \"articles\": [3]",
            "Category:Other\", \"articles\": [3]",
        ),
    )
    .unwrap();
    let missing = invoke("preview-topic", &[input.as_os_str()]);
    assert_eq!(missing.status.code(), Some(0));
    fs::write(
        &input,
        base.replace(
            "Category:Math\", \"articles\": [3]",
            "Category:Other\", \"articles\": [3]",
        )
        .replace("Category:Math\"]", "Category:Missing\"]"),
    )
    .unwrap();
    let invalid = invoke("preview-topic", &[input.as_os_str()]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stdout.is_empty());
    assert!(String::from_utf8(invalid.stderr)
        .unwrap()
        .contains("topic preview rejected"));
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn cli_json_preview_is_deterministic_and_explicitly_untrusted() {
    let (parent, _) = fixture(false);
    let input = parent.join("topic.json");
    let first = r#"{
        "snapshot_id": "enwiki-20261001",
        "roots": ["Category:Math"],
        "include": [101],
        "exclude": [3],
        "depth_limit": 1,
        "page_limit": 10,
        "categories": [
            {"name": "Category:Math", "articles": [3, 2], "children": []},
            {"name": "Category:Other", "articles": [7], "children": []}
        ],
        "redirects": [{"from": 101, "to": 2}]
    }"#;
    fs::write(&input, first).unwrap();
    let args = [std::ffi::OsStr::new("--json"), input.as_os_str()];
    let output = invoke("preview-topic", &args);
    assert!(output.status.success(), "{output:?}");
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(parsed["schema_version"], 1);
    assert_eq!(parsed["source"], "local-untrusted-category-graph");
    assert_eq!(parsed["source_authenticated"], false);
    assert_eq!(parsed["publisher_signature_verified"], false);
    assert_eq!(parsed["offline_ready"], false);
    assert_eq!(parsed["pack_installed"], false);
    assert_eq!(parsed["snapshot_label"], "enwiki-20261001");
    assert_eq!(parsed["selected_page_ids"], serde_json::json!([2]));
    assert_eq!(parsed["selected_page_count"], 1);
    assert_eq!(parsed["visited_category_count"], 1);
    assert_eq!(parsed["explicit_include_ids"], 1);
    assert_eq!(parsed["explicit_exclude_ids"], 1);
    assert_eq!(parsed["largest_category"]["name"], "Category:Math");
    assert!(parsed["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|warning| warning == "Resolved redirect: 101 -> 2"));
    for key in ["definition_sha256", "graph_sha256", "selection_sha256"] {
        assert_eq!(parsed[key].as_str().unwrap().len(), 64);
    }

    // Record order and member order must not change the machine-readable
    // selection, which is suitable for an exact-receipt GUI preview.
    let reordered = first.replace(
        r#"{"name": "Category:Math", "articles": [3, 2], "children": []},
            {"name": "Category:Other", "articles": [7], "children": []}"#,
        r#"{"name": "Category:Other", "articles": [7], "children": []},
            {"name": "Category:Math", "articles": [2, 3], "children": []}"#,
    );
    fs::write(&input, reordered).unwrap();
    let second = invoke("preview-topic", &args);
    assert!(second.status.success(), "{second:?}");
    let again: serde_json::Value = serde_json::from_slice(&second.stdout).unwrap();
    assert_ne!(parsed["input_sha256"], again["input_sha256"]);
    let mut normalized = parsed.clone();
    normalized.as_object_mut().unwrap().remove("input_sha256");
    let mut reordered_normalized = again.clone();
    reordered_normalized
        .as_object_mut()
        .unwrap()
        .remove("input_sha256");
    assert_eq!(normalized, reordered_normalized);

    fs::write(
        &input,
        first.replace("Category:Math\"]", "Category:Missing\"]"),
    )
    .unwrap();
    let invalid = invoke("preview-topic", &args);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stdout.is_empty());
    let usage = invoke(
        "preview-topic",
        &[
            std::ffi::OsStr::new("--json"),
            input.as_os_str(),
            input.as_os_str(),
        ],
    );
    assert_eq!(usage.status.code(), Some(2));
    fs::remove_dir_all(parent).unwrap();
}

/// PACK-002: one table of a public SQL dump, gzipped, as Wikimedia names it.
fn sql_table(dir: &std::path::Path, table: &str, columns: &[&str], rows: &[&str]) {
    use std::io::Write;
    let mut sql = format!(
        "/*M!999999\\- enable the sandbox mode */ \n-- MariaDB dump 10.19\nDROP TABLE IF EXISTS `{table}`;\nCREATE TABLE `{table}` (\n"
    );
    for column in columns {
        sql.push_str(&format!("  `{column}` int NOT NULL,\n"));
    }
    sql.push_str(&format!(
        "  PRIMARY KEY (`{}`)\n) ENGINE=InnoDB;\n",
        columns[0]
    ));
    sql.push_str(&format!(
        "INSERT INTO `{table}` VALUES\n{};\n",
        rows.join(",\n")
    ));
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(sql.as_bytes()).unwrap();
    fs::write(
        dir.join(format!("testwiki-20261101-{table}.sql.gz")),
        encoder.finish().unwrap(),
    )
    .unwrap();
}

/// The positional arguments of the category test topic.
fn args(dir: &std::path::Path) -> Vec<std::ffi::OsString> {
    [
        "--depth",
        "1",
        dir.to_str().unwrap(),
        "testwiki",
        "20261101",
        "physics",
    ]
    .iter()
    .map(|a| a.into())
    .collect()
}

#[test]
fn cli_resolves_a_topic_from_public_dump_category_tables() {
    let (dir, _) = fixture(false);
    let page = [
        "page_id",
        "page_namespace",
        "page_title",
        "page_is_redirect",
        "page_is_new",
        "page_random",
        "page_touched",
        "page_links_updated",
        "page_latest",
        "page_len",
        "page_content_model",
        "page_lang",
    ];
    sql_table(
        &dir,
        "page",
        &page,
        &[
            "(1,0,'Force',0,0,0.5,'20261101000000',NULL,10,5,'wikitext',NULL)",
            "(2,0,'Lever',0,0,0.5,'20261101000000',NULL,20,5,'wikitext',NULL)",
            "(3,0,'Kept_out',0,0,0.5,'20261101000000',NULL,30,5,'wikitext',NULL)",
            "(100,14,'Mechanics',0,0,0.5,'20261101000000',NULL,40,5,'wikitext',NULL)",
            "(101,14,'Physics_stubs',0,0,0.5,'20261101000000',NULL,50,5,'wikitext',NULL)",
        ],
    );
    sql_table(
        &dir,
        "linktarget",
        &["lt_id", "lt_namespace", "lt_title"],
        &[
            "(1,14,'Physics')",
            "(2,14,'Mechanics')",
            "(3,14,'Physics_stubs')",
            "(4,0,'Kept_out')",
        ],
    );
    let link = [
        "cl_from",
        "cl_sortkey",
        "cl_timestamp",
        "cl_sortkey_prefix",
        "cl_type",
        "cl_collation_id",
        "cl_target_id",
    ];
    sql_table(
        &dir,
        "categorylinks",
        &link,
        &[
            "(1,'F','2026-01-01 00:00:00','','page',1,1)",
            "(100,'M','2026-01-01 00:00:00','','subcat',1,1)",
            "(101,'S','2026-01-01 00:00:00','','subcat',1,1)",
            "(2,'L','2026-01-01 00:00:00','','page',1,2)",
            "(3,'K','2026-01-01 00:00:00','','page',1,3)",
        ],
    );
    sql_table(
        &dir,
        "redirect",
        &[
            "rd_from",
            "rd_namespace",
            "rd_title",
            "rd_interwiki",
            "rd_fragment",
        ],
        &["(9,0,'Force','','')"],
    );
    sql_table(
        &dir,
        "page_props",
        &["pp_page", "pp_propname", "pp_value", "pp_sortkey"],
        &["(101,'hiddencat','',NULL)"],
    );
    let args = |json: bool| {
        let mut args: Vec<std::ffi::OsString> = Vec::new();
        if json {
            args.push("--json".into());
        }
        for value in [
            "--depth",
            "1",
            dir.to_str().unwrap(),
            "testwiki",
            "20261101",
            "physics",
        ] {
            args.push(value.into());
        }
        args
    };
    let run = |json: bool| {
        let args = args(json);
        let refs: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        invoke("resolve-dump-topic", &refs)
    };
    let text = run(false);
    assert!(
        text.status.success(),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    let stdout = String::from_utf8(text.stdout).unwrap();
    assert!(
        stdout.starts_with(
            "2 articles from 3 categories (depth 1, limit 50000); 1 hidden categories skipped."
        ),
        "{stdout}"
    );
    assert!(stdout.contains("Skipped administrative category: Category:Physics stubs"));
    let first = run(true);
    let second = run(true);
    assert!(first.status.success());
    assert_eq!(
        first.stdout, second.stdout,
        "the same tables and rules must resolve identically"
    );
    let value: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(value["roots"], serde_json::json!(["Category:Physics"]));
    assert_eq!(
        value["selection"],
        serde_json::json!([{"page_id": 1, "title": "Force"}, {"page_id": 2, "title": "Lever"}])
    );
    assert_eq!(value["tables"].as_object().unwrap().len(), 5);

    // PACK-002: related articles from pagelinks. Force and Lever both link
    // to Kept out (only in the hidden category); a talk page's link to it
    // is not counted.
    sql_table(
        &dir,
        "pagelinks",
        &["pl_from", "pl_from_namespace", "pl_target_id"],
        &["(1,0,4)", "(2,0,4)", "(7,1,4)"],
    );
    let related = |extra: &[&str]| {
        let mut args: Vec<std::ffi::OsString> = vec!["--related".into(), "2".into(), "5".into()];
        args.extend(extra.iter().map(|a| a.into()));
        args.extend(self::args(&dir));
        let refs: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        invoke("resolve-dump-topic", &refs)
    };
    let added = related(&[]);
    let stdout = String::from_utf8(added.stdout).unwrap();
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert!(stdout.starts_with("3 articles"), "{stdout}");
    assert!(
        stdout.contains("  Kept out — linked from 2 selected articles (2 across the wiki)"),
        "{stdout}"
    );
    let hub = related(&["--hub-limit", "1"]);
    let stdout = String::from_utf8(hub.stdout).unwrap();
    assert!(stdout.contains("Related articles added (0,"), "{stdout}");
    let lone = invoke(
        "resolve-dump-topic",
        &[
            std::ffi::OsStr::new("--hub-limit"),
            std::ffi::OsStr::new("1"),
            dir.as_os_str(),
            std::ffi::OsStr::new("testwiki"),
            std::ffi::OsStr::new("20261101"),
            std::ffi::OsStr::new("physics"),
        ],
    );
    assert!(!lone.status.success(), "--hub-limit needs --related");
    // --skip-template-links needs --related and the templatelinks table.
    let alone = invoke(
        "resolve-dump-topic",
        &[
            std::ffi::OsStr::new("--skip-template-links"),
            dir.as_os_str(),
            std::ffi::OsStr::new("testwiki"),
            std::ffi::OsStr::new("20261101"),
            std::ffi::OsStr::new("physics"),
        ],
    );
    assert!(
        !alone.status.success(),
        "--skip-template-links needs --related"
    );
    assert!(
        String::from_utf8_lossy(&alone.stderr).contains("--skip-template-links needs --related")
    );
    let missing = related(&["--skip-template-links"]);
    assert!(!missing.status.success(), "templatelinks is not there");
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains("templatelinks"),
        "{}",
        String::from_utf8_lossy(&missing.stderr)
    );
    sql_table(
        &dir,
        "templatelinks",
        &["tl_from", "tl_from_namespace", "tl_target_id"],
        &["(1,0,9)", "(2,0,9)"],
    );
    let skipped = related(&["--skip-template-links"]);
    let stdout = String::from_utf8(skipped.stdout).unwrap();
    assert!(
        skipped.status.success(),
        "{}",
        String::from_utf8_lossy(&skipped.stderr)
    );
    // Template 9 is not a known page, so nothing is left out.
    assert!(
        stdout.contains("0 links from templates the articles transclude left out"),
        "{stdout}"
    );
    assert!(stdout.contains("  Kept out — linked from 2 selected articles"));
    fs::remove_file(dir.join("testwiki-20261101-templatelinks.sql.gz")).unwrap();
    fs::remove_file(dir.join("testwiki-20261101-pagelinks.sql.gz")).unwrap();

    // PACK-005: a definition pinning these tables resolves to the same
    // pages; a table it does not pin is refused.
    let digest = |name: &str| {
        use sha2::Digest;
        format!(
            "{:x}",
            sha2::Sha256::digest(
                fs::read(dir.join(format!("testwiki-20261101-{name}.sql.gz"))).unwrap()
            )
        )
    };
    let names = [
        "page",
        "linktarget",
        "categorylinks",
        "redirect",
        "page_props",
    ];
    let mut pinned: serde_json::Map<String, serde_json::Value> = names
        .iter()
        .map(|n| ((*n).to_owned(), digest(n).into()))
        .collect();
    let write = |pinned: &serde_json::Map<String, serde_json::Value>| {
        let path = dir.join("topic.json");
        let json = serde_json::json!({
            "schema": 1, "definition_id": "physics", "pack_id": "physics", "name": "Physics",
            "project": "testwiki", "language": "en",
            "source": {"generation": "2026-11-01", "inventory_sha256": "ab".repeat(32),
                       "member": "testwiki-2026-11-01-p1p2.xml.bz2", "member_sha256": "cd".repeat(32)},
            "categories": {"roots": ["Category:Physics"], "depth": 1, "page_limit": 10, "tables": pinned},
        });
        fs::write(&path, json.to_string()).unwrap();
        path
    };
    let definition = write(&pinned);
    let manifest = invoke(
        "resolve-definition",
        &[
            "--manifest".as_ref(),
            definition.as_os_str(),
            dir.as_os_str(),
        ],
    );
    assert!(
        manifest.status.success(),
        "{}",
        String::from_utf8_lossy(&manifest.stderr)
    );
    assert_eq!(
        String::from_utf8(manifest.stdout).unwrap(),
        "1\tForce\n2\tLever\n"
    );
    pinned.insert("page".into(), "0".repeat(64).into());
    let changed = write(&pinned);
    let refused = invoke(
        "resolve-definition",
        &[changed.as_os_str(), dir.as_os_str()],
    );
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("page table has SHA-256"));

    let missing = invoke(
        "resolve-dump-topic",
        &[
            dir.as_os_str(),
            "testwiki".as_ref(),
            "20261101".as_ref(),
            "Category:Nope".as_ref(),
        ],
    );
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("does not exist"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn cli_lists_wikiproject_tagged_articles_with_a_manifest() {
    let (dir, _) = fixture(false);
    let page = [
        "page_id",
        "page_namespace",
        "page_title",
        "page_is_redirect",
        "page_is_new",
        "page_random",
        "page_touched",
        "page_links_updated",
        "page_latest",
        "page_len",
        "page_content_model",
        "page_lang",
    ];
    let row = |id: u32, ns: i32, title: &str| {
        format!("({id},{ns},'{title}',0,0,0.5,'20261101000000',NULL,{id}0,5,'wikitext',NULL)")
    };
    let rows = [
        row(1, 0, "Algebra"),
        row(2, 0, "Force"),
        row(50, 1, "Algebra"),
        row(51, 1, "Force"),
    ];
    let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
    sql_table(&dir, "page", &page, &refs);
    sql_table(
        &dir,
        "linktarget",
        &["lt_id", "lt_namespace", "lt_title"],
        &[
            "(1,14,'Start-Class_mathematics_articles')",
            "(2,14,'GA-Class_physics_articles')",
        ],
    );
    sql_table(
        &dir,
        "categorylinks",
        &[
            "cl_from",
            "cl_sortkey",
            "cl_timestamp",
            "cl_sortkey_prefix",
            "cl_type",
            "cl_collation_id",
            "cl_target_id",
        ],
        &[
            "(50,'A','2026-01-01 00:00:00','','page',1,1)",
            "(50,'A','2026-01-01 00:00:00','','page',1,2)",
            "(51,'F','2026-01-01 00:00:00','','page',1,2)",
        ],
    );
    sql_table(
        &dir,
        "redirect",
        &[
            "rd_from",
            "rd_namespace",
            "rd_title",
            "rd_interwiki",
            "rd_fragment",
        ],
        &["(9,0,'Force','','')"],
    );
    let manifest = dir.join("tagged.tsv");
    let run = |extra: &[&str]| {
        let mut args: Vec<std::ffi::OsString> = extra.iter().map(|a| a.into()).collect();
        for value in [
            dir.to_str().unwrap(),
            "testwiki",
            "20261101",
            "mathematics",
            "physics",
        ] {
            args.push(value.into());
        }
        let refs: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        invoke("resolve-project-tags", &refs)
    };
    let text = run(&["--manifest", manifest.to_str().unwrap()]);
    assert!(
        text.status.success(),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    let report = String::from_utf8(text.stdout).unwrap();
    assert!(
        report.contains("mathematics: 1 articles (talk pages by class: Start 1)"),
        "{report}"
    );
    assert!(
        report.contains("physics: 2 articles (talk pages by class: GA 2)"),
        "{report}"
    );
    assert!(
        report.contains("All subjects together: 2 articles"),
        "{report}"
    );
    assert!(
        report.contains("Tagged by how many subjects: 1 by 1, 1 by 2"),
        "{report}"
    );
    assert_eq!(
        fs::read_to_string(&manifest).unwrap(),
        "1\tAlgebra\n2\tForce\n"
    );

    // An existing manifest is never overwritten.
    let again = run(&["--manifest", manifest.to_str().unwrap()]);
    assert_eq!(again.status.code(), Some(1));

    let json = run(&["--json"]);
    assert!(json.status.success());
    let parsed: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(parsed["articles"], 2);
    assert_eq!(parsed["subjects"][1]["articles"], 2);
    assert_eq!(parsed["tagged_by_n_subjects"], serde_json::json!([1, 1]));

    // No subject is a usage error.
    let none = invoke(
        "resolve-project-tags",
        &[
            dir.as_os_str(),
            std::ffi::OsStr::new("testwiki"),
            std::ffi::OsStr::new("20261101"),
        ],
    );
    assert_eq!(none.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&none.stderr).contains("subject"));
}

#[test]
fn cli_adds_untagged_articles_of_mostly_tagged_categories() {
    let (dir, _) = fixture(false);
    let page = [
        "page_id",
        "page_namespace",
        "page_title",
        "page_is_redirect",
        "page_is_new",
        "page_random",
        "page_touched",
        "page_links_updated",
        "page_latest",
        "page_len",
        "page_content_model",
        "page_lang",
    ];
    let row = |id: u32, title: &str| {
        format!("({id},0,'{title}',0,0,0.5,'20261101000000',NULL,{id}0,5,'wikitext',NULL)")
    };
    let rows = [
        row(1, "Graph"),
        row(2, "Tree"),
        row(3, "Planar_cover"),
        row(4, "Die_Hard"),
    ];
    let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
    sql_table(&dir, "page", &page, &refs);
    sql_table(
        &dir,
        "linktarget",
        &["lt_id", "lt_namespace", "lt_title"],
        &["(1,14,'Graph_theory')", "(2,14,'Films')"],
    );
    let link = [
        "cl_from",
        "cl_sortkey",
        "cl_timestamp",
        "cl_sortkey_prefix",
        "cl_type",
        "cl_collation_id",
        "cl_target_id",
    ];
    sql_table(
        &dir,
        "categorylinks",
        &link,
        &[
            "(1,'G','2026-01-01 00:00:00','','page',1,1)",
            "(2,'T','2026-01-01 00:00:00','','page',1,1)",
            "(3,'P','2026-01-01 00:00:00','','page',1,1)",
            "(4,'D','2026-01-01 00:00:00','','page',1,2)",
            "(1,'G','2026-01-01 00:00:00','','page',1,2)",
        ],
    );
    let tagged = dir.join("tagged.tsv");
    fs::write(&tagged, "1\tGraph\n2\tTree\n").unwrap();
    let categories = dir.join("categories.txt");
    fs::write(&categories, "Category:Graph theory\nCategory:Films\n").unwrap();
    let out = dir.join("combined.tsv");
    let run = |extra: &[&str]| {
        let mut args: Vec<std::ffi::OsString> = extra.iter().map(|a| a.into()).collect();
        for value in [
            tagged.to_str().unwrap(),
            categories.to_str().unwrap(),
            dir.to_str().unwrap(),
            "testwiki",
            "20261101",
        ] {
            args.push(value.into());
        }
        let refs: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        invoke("add-mostly-tagged", &refs)
    };
    let text = run(&["--min-tagged", "2", "--manifest", out.to_str().unwrap()]);
    assert!(
        text.status.success(),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    let report = String::from_utf8(text.stdout).unwrap();
    assert!(
        report.contains("1 of 2 categories are at least 50% tagged"),
        "{report}"
    );
    assert!(report.contains("Added 1 untagged articles"), "{report}");
    assert!(report.contains("left out 1 untagged"), "{report}");
    assert_eq!(
        fs::read_to_string(&out).unwrap(),
        "1\tGraph\n2\tTree\n3\tPlanar cover\n"
    );
    let json = run(&["--json", "--min-tagged", "2"]);
    let parsed: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(parsed["added"][0]["category"], "Category:Graph theory");
    assert_eq!(parsed["left_out"][0]["title"], "Die Hard");
    // With the default of three tagged articles, no category counts.
    let strict = run(&["--json"]);
    let parsed: serde_json::Value = serde_json::from_slice(&strict.stdout).unwrap();
    assert_eq!(parsed["added"], serde_json::json!([]));
    // A malformed manifest and a bad share are refused.
    fs::write(&tagged, "Graph\n").unwrap();
    assert_eq!(run(&[]).status.code(), Some(1));
    fs::write(&tagged, "1\tGraph\n").unwrap();
    assert_eq!(run(&["--share", "300"]).status.code(), Some(1));
}

#[test]
fn cli_splits_a_manifest_into_a_series_of_definitions_one_member_each() {
    let (dir, _) = fixture(false);
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let inventory = dir.join("SHA256SUMS");
    fs::write(
        &inventory,
        format!("{a}  enwiki-2026-11-01-p1p100.xml.bz2\n{b}  enwiki-2026-11-01-p101p200.xml.bz2\n"),
    )
    .unwrap();
    let manifest = dir.join("maths.tsv");
    fs::write(
        &manifest,
        "1\tRing\n2\tAlgebra\n3\tGroup\n150\tKnot\n500\tNewer\n",
    )
    .unwrap();
    let out = dir.join("series");
    let run = || {
        let args: Vec<std::ffi::OsString> = [
            "--pack-size",
            "2",
            "--image-width",
            "960",
            manifest.to_str().unwrap(),
            inventory.to_str().unwrap(),
            "enwiki",
            "en",
            "2026-11-01",
            "enwiki-maths",
            "Mathematics",
            out.to_str().unwrap(),
        ]
        .iter()
        .map(|a| a.into())
        .collect();
        let refs: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        invoke("split-series", &refs)
    };
    let first = run();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let report = String::from_utf8(first.stdout).unwrap();
    assert!(
        report.contains(
            "3 packs of at most 2 from 2 dump members, 4 articles; 1 articles are in no member"
        ),
        "{report}"
    );
    let series: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("series.json")).unwrap()).unwrap();
    assert_eq!(series["packs"][0]["pack_id"], "enwiki-maths-01");
    assert_eq!(series["packs"][0]["first"], "Algebra");
    assert_eq!(
        series["packs"][2]["member"],
        "enwiki-2026-11-01-p101p200.xml.bz2"
    );
    assert_eq!(series["outside_every_member"][0]["title"], "Newer");
    // The split checks each definition before writing it.
    let definition = out.join("enwiki-maths-03.json");
    let text = fs::read_to_string(&definition).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["name"], "Mathematics 3 of 3");
    assert_eq!(parsed["include"], serde_json::json!(["Knot"]));
    assert_eq!(parsed["source"]["member_sha256"], b);
    assert_eq!(parsed["image_width"], 960);
    assert_eq!(series["image_width"], 960);
    // The output directory is never reused.
    assert_eq!(run().status.code(), Some(1));
}
