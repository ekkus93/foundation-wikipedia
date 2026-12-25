//! TRUST-003 / ADR 0012: hostile `FWPACK02` packs against the installed
//! library, through the same API the apps use. Every refused pack must
//! leave nothing behind: no listed pack, no file in the library.
//!
//! The container and manifest rules are also unit-tested in
//! `wiki-pack-format` (v2) and the library's own tests; these check that
//! the app-facing boundary refuses them with a typed error and no residue.

mod support;

use std::path::Path;
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use support::*;
use wiki_ffi::android::{LibraryError, OfflineLibrary, PackSource};
use wiki_model::Article;
use wiki_pack_builder::v2_pack::{article_pack, image_volume, BuiltPack, PackLabel};
use wiki_pack_format::manifest::Origin;
use wiki_pack_format::signature::TrustedKey;
use wiki_pack_format::v2::manifest::{Manifest, Object, TRANSCRIPT_PREFIX};
use wiki_store::library::{Library, LibraryError as StoreError};

/// Reads pack bytes held in memory.
struct BytesSource(Mutex<(Vec<u8>, usize)>);

impl PackSource for BytesSource {
    fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError> {
        let mut state = self.0.lock().unwrap();
        let (bytes, at) = &mut *state;
        let end = (*at + max_bytes as usize).min(bytes.len());
        let chunk = bytes[*at..end].to_vec();
        *at = end;
        Ok(chunk)
    }
}

fn try_install(library: &OfflineLibrary, bytes: &[u8]) -> Result<(), LibraryError> {
    library
        .install_pack_stream(
            Arc::new(BytesSource(Mutex::new((bytes.to_vec(), 0)))),
            Arc::new(Reviewer::default()),
            (bytes.len() as u64).max(1),
        )
        .map(|_| ())
}

fn files_under(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for sub in ["packs", "images", "incoming"] {
        if let Ok(entries) = std::fs::read_dir(dir.join(sub)) {
            for entry in entries {
                found.push(format!(
                    "{sub}/{}",
                    entry.unwrap().file_name().to_string_lossy()
                ));
            }
        }
    }
    found.sort();
    found
}

/// Install `bytes`, expect a refusal, and check nothing was left behind.
fn refused(dir: &Path, library: &OfflineLibrary, bytes: &[u8]) -> LibraryError {
    let before = library.list_packs().unwrap();
    let files_before = files_under(&dir.join("library").join("library"));
    let error = try_install(library, bytes).expect_err("a hostile pack installed");
    assert_eq!(library.list_packs().unwrap(), before, "{error:?}: listed");
    assert_eq!(
        files_under(&dir.join("library").join("library")),
        files_before,
        "{error:?}: residue"
    );
    error
}

fn base_article(page_id: u64) -> Article {
    article(page_id, "Moon", "The Moon orbits the Earth.")
}

fn moon_pack() -> BuiltPack {
    article_pack(&label("moon", 1), vec![(base_article(1), vec![])], vec![]).unwrap()
}

fn png() -> Vec<u8> {
    RED_PNG.to_vec()
}

fn volume_of(images: Vec<(&str, Vec<u8>)>) -> BuiltPack {
    let mut label = label("moon-images", 1);
    label.lineage = "enwiki/images/moon".into();
    image_volume(
        &label,
        images
            .into_iter()
            .map(|(mime, bytes)| (mime.to_owned(), bytes))
            .collect(),
    )
    .unwrap()
}

fn field(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u64).to_be_bytes());
    out.extend_from_slice(value.as_bytes());
}

/// The identity transcript of `manifest` exactly as written, with no
/// validation (the real encoder refuses invalid manifests), so hostile
/// manifests can be framed.
fn raw_transcript(manifest: &Manifest) -> Vec<u8> {
    let mut out = TRANSCRIPT_PREFIX.to_vec();
    out.extend_from_slice(&3u32.to_be_bytes());
    field(&mut out, &manifest.pack_id);
    field(&mut out, &manifest.project);
    field(&mut out, &manifest.snapshot);
    match &manifest.origin {
        Origin::Official { publisher } => {
            out.push(1);
            field(&mut out, publisher);
        }
        Origin::Custom { definition_id } => {
            out.push(2);
            field(&mut out, definition_id);
        }
    }
    out.push(manifest.kind.tag());
    field(&mut out, &manifest.lineage);
    out.extend_from_slice(&manifest.version.to_be_bytes());
    out.extend_from_slice(&(manifest.image_volumes.len() as u64).to_be_bytes());
    for volume in &manifest.image_volumes {
        field(&mut out, volume);
    }
    out.push(manifest.source.kind.tag());
    field(&mut out, &manifest.source.snapshot_id);
    field(&mut out, &manifest.source.manifest_sha256);
    field(&mut out, &manifest.definition_sha256);
    field(&mut out, &manifest.license.text_spdx);
    match &manifest.license.attribution_object {
        None => out.push(0),
        Some(path) => {
            out.push(1);
            field(&mut out, path);
        }
    }
    out.extend_from_slice(&manifest.counts.articles.to_be_bytes());
    out.extend_from_slice(&manifest.counts.titles.to_be_bytes());
    out.extend_from_slice(&manifest.counts.images.to_be_bytes());
    out.extend_from_slice(&(manifest.objects.len() as u64).to_be_bytes());
    for object in &manifest.objects {
        field(&mut out, &object.path);
        field(&mut out, &object.sha256);
        out.extend_from_slice(&object.bytes.to_be_bytes());
    }
    out
}

/// Frame a transcript and object bytes (in the order given) as a pack.
fn frame(transcript: &[u8], objects: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = b"FWPACK02".to_vec();
    out.extend_from_slice(&(transcript.len() as u32).to_be_bytes());
    out.extend_from_slice(transcript);
    out.push(0);
    for (_, bytes) in objects {
        out.extend_from_slice(bytes);
    }
    out
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// `built` with `edit` applied to its manifest and contents, framed raw.
fn edited(
    built: &BuiltPack,
    edit: impl FnOnce(&mut Manifest, &mut Vec<(String, Vec<u8>)>),
) -> Vec<u8> {
    let mut manifest = built.manifest.clone();
    let mut contents = built.contents.clone();
    edit(&mut manifest, &mut contents);
    frame(&raw_transcript(&manifest), &contents)
}

#[test]
fn the_raw_framing_matches_the_real_writer() {
    // The control for every crafted pack below.
    let built = moon_pack();
    assert_eq!(edited(&built, |_, _| {}), built.bytes(None).unwrap());
    let dir = test_dir("hostile-control");
    let library = library(&dir.0);
    try_install(&library, &edited(&built, |_, _| {})).unwrap();
}

#[test]
fn object_names_outside_the_pack_layout_are_refused() {
    let dir = test_dir("hostile-names");
    let library = library(&dir.0);
    let built = moon_pack();
    for name in [
        "../articles.shard",
        "/articles.shard",
        "articles.shard/",
        "Articles.shard",
        "articles.shard\0",
        "images/../records.bin",
        "image-index.json",
        "manifest.json",
        "library.sqlite",
        "",
    ] {
        let bytes = edited(&built, |manifest, contents| {
            manifest.objects[0].path = name.into();
            contents[0].0 = name.into();
        });
        assert_eq!(
            refused(&dir.0, &library, &bytes),
            LibraryError::VerificationFailed,
            "{name:?}"
        );
    }
    // An extra object, even a well-formed one, is not part of an article pack.
    let bytes = edited(&built, |manifest, contents| {
        let extra = b"extra".to_vec();
        manifest.objects.push(Object {
            path: "notes.txt".into(),
            sha256: sha(&extra),
            bytes: extra.len() as u64,
        });
        contents.push(("notes.txt".into(), extra));
    });
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::VerificationFailed
    );
}

#[test]
fn identity_fields_cannot_name_a_path_and_files_are_named_by_digest() {
    let dir = test_dir("hostile-identity");
    let library = library(&dir.0);
    let built = moon_pack();
    type Edit = Box<dyn Fn(&mut Manifest)>;
    let cases: Vec<Edit> = vec![
        Box::new(|m| m.pack_id = "../../escape".into()),
        Box::new(|m| m.pack_id = "a/b".into()),
        Box::new(|m| m.lineage = "../enwiki".into()),
        Box::new(|m| m.lineage = "/etc/passwd".into()),
        Box::new(|m| m.lineage = "enwiki//moon".into()),
        Box::new(|m| m.project = "../x".into()),
        Box::new(|m| m.snapshot = "2026/11/01".into()),
        Box::new(|m| m.image_volumes = vec!["../images".into()]),
        Box::new(|m| m.version = 0),
    ];
    for (n, case) in cases.iter().enumerate() {
        let bytes = edited(&built, |manifest, _| case(manifest));
        eprintln!("identity case {n}");
        assert_eq!(
            refused(&dir.0, &library, &bytes),
            LibraryError::VerificationFailed,
            "case {n}"
        );
    }
    try_install(&library, &built.bytes(None).unwrap()).unwrap();
    assert_eq!(
        files_under(&dir.0.join("library").join("library")),
        vec![format!("packs/{}.wpack", built.digest())]
    );
}

#[test]
fn reinstalling_an_installed_pack_never_replaces_its_bytes() {
    let dir = test_dir("hostile-reinstall");
    let library = library(&dir.0);
    let bytes = moon_pack().bytes(None).unwrap();
    try_install(&library, &bytes).unwrap();
    let path = dir
        .0
        .join("library/library/packs")
        .join(format!("{}.wpack", moon_pack().digest()));
    let before = std::fs::read(&path).unwrap();
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::AlreadyInstalled
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn length_and_count_bombs_are_refused_without_reading_on() {
    let dir = test_dir("hostile-bombs");
    let library = library(&dir.0);
    let good = moon_pack().bytes(None).unwrap();
    // A transcript length far beyond the pack (and the limit).
    let mut bomb = good.clone();
    bomb[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(
        refused(&dir.0, &library, &bomb),
        LibraryError::VerificationFailed
    );
    // A field length of u64::MAX inside the transcript.
    let mut transcript = raw_transcript(&moon_pack().manifest);
    let at = TRANSCRIPT_PREFIX.len() + 4;
    transcript[at..at + 8].copy_from_slice(&u64::MAX.to_be_bytes());
    let bytes = frame(&transcript, &moon_pack().contents);
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::VerificationFailed
    );
    // An object count of u64::MAX.
    let manifest = moon_pack().manifest;
    let mut transcript = raw_transcript(&manifest);
    let objects_at = transcript.len()
        - manifest
            .objects
            .iter()
            .map(|o| 8 + o.path.len() + 8 + o.sha256.len() + 8)
            .sum::<usize>()
        - 8;
    transcript[objects_at..objects_at + 8].copy_from_slice(&u64::MAX.to_be_bytes());
    let bytes = frame(&transcript, &moon_pack().contents);
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::VerificationFailed
    );
    // More signatures than allowed.
    let mut many = good[..good.len()].to_vec();
    let count_at = 12 + u32::from_be_bytes(good[8..12].try_into().unwrap()) as usize;
    many[count_at] = 200;
    assert_eq!(
        refused(&dir.0, &library, &many),
        LibraryError::VerificationFailed
    );
}

#[test]
fn sizes_that_lie_truncation_and_trailing_bytes_are_refused() {
    let dir = test_dir("hostile-sizes");
    let library = library(&dir.0);
    let built = moon_pack();
    for delta in [-1i64, 1] {
        let bytes = edited(&built, |manifest, _| {
            manifest.objects[0].bytes = (manifest.objects[0].bytes as i64 + delta) as u64;
        });
        assert_eq!(
            refused(&dir.0, &library, &bytes),
            LibraryError::VerificationFailed,
            "{delta}"
        );
    }
    let good = built.bytes(None).unwrap();
    for cut in [0, 7, 8, 12, 40, good.len() / 2, good.len() - 1] {
        assert!(
            matches!(
                refused(&dir.0, &library, &good[..cut.max(1)]),
                LibraryError::VerificationFailed
                    | LibraryError::SourceFailed
                    | LibraryError::Storage { .. }
            ),
            "cut at {cut}"
        );
    }
    let mut trailing = good.clone();
    trailing.extend_from_slice(b"more");
    assert_eq!(
        refused(&dir.0, &library, &trailing),
        LibraryError::VerificationFailed
    );
}

#[test]
fn other_framings_are_named_and_garbage_is_refused() {
    let dir = test_dir("hostile-framing");
    let library = library(&dir.0);
    let good = moon_pack().bytes(None).unwrap();
    let mut old = good.clone();
    old[..8].copy_from_slice(b"FWPACK01");
    assert_eq!(
        refused(&dir.0, &library, &old),
        LibraryError::FormatNoLongerSupported
    );
    let mut newer = good.clone();
    newer[..8].copy_from_slice(b"FWPACK09");
    assert_eq!(
        refused(&dir.0, &library, &newer),
        LibraryError::NeedsNewerApp
    );
    let mut garbage = good.clone();
    garbage[..8].copy_from_slice(b"PK\x03\x04zip!");
    assert_eq!(
        refused(&dir.0, &library, &garbage),
        LibraryError::VerificationFailed
    );
}

#[test]
fn a_flipped_byte_in_any_object_or_swapped_objects_fail_their_digests() {
    let dir = test_dir("hostile-flips");
    let library = library(&dir.0);
    let built = moon_pack();
    for index in 0..built.contents.len() {
        for at in [
            0,
            built.contents[index].1.len() / 2,
            built.contents[index].1.len() - 1,
        ] {
            let bytes = edited(&built, |_, contents| contents[index].1[at] ^= 0x40);
            assert_eq!(
                refused(&dir.0, &library, &bytes),
                LibraryError::VerificationFailed
            );
        }
    }
    let bytes = edited(&built, |_, contents| {
        let first = contents[0].1.clone();
        contents[0].1 = contents[1].1.clone();
        contents[1].1 = first;
    });
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::VerificationFailed
    );
}

#[test]
fn flipping_any_manifest_byte_never_panics_or_escapes() {
    let dir = test_dir("hostile-manifest-flips");
    let library = library(&dir.0);
    let good = moon_pack().bytes(None).unwrap();
    let length = u32::from_be_bytes(good[8..12].try_into().unwrap()) as usize;
    for at in 12..12 + length {
        let mut bytes = good.clone();
        bytes[at] ^= 0x01;
        // A flip may still spell a valid, different pack; anything it
        // installs is a whole pack named by its digest, then removed.
        if try_install(&library, &bytes).is_ok() {
            for pack in library.list_packs().unwrap() {
                library.remove_pack(pack.digest).unwrap();
            }
        }
        for file in files_under(&dir.0.join("library").join("library")) {
            assert!(
                file.starts_with("packs/") || file.starts_with("images/"),
                "{file}"
            );
        }
    }
}

#[test]
fn noncanonical_manifests_are_refused() {
    let dir = test_dir("hostile-canonical");
    let library = library(&dir.0);
    let built = moon_pack();
    // Objects listed out of order.
    let bytes = edited(&built, |manifest, contents| {
        manifest.objects.reverse();
        contents.reverse();
    });
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::VerificationFailed
    );
    // An uppercase digest.
    let bytes = edited(&built, |manifest, _| {
        manifest.objects[0].sha256 = manifest.objects[0].sha256.to_uppercase();
    });
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::VerificationFailed
    );
    // The same object twice.
    let bytes = edited(&built, |manifest, contents| {
        manifest.objects.insert(1, manifest.objects[0].clone());
        contents.insert(1, contents[0].clone());
    });
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::VerificationFailed
    );
    // Counts that disagree with the record table.
    let bytes = edited(&built, |manifest, _| manifest.counts.articles += 1);
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::VerificationFailed
    );
    // A wrong manifest version.
    let mut transcript = raw_transcript(&built.manifest);
    let at = TRANSCRIPT_PREFIX.len();
    transcript[at..at + 4].copy_from_slice(&2u32.to_be_bytes());
    assert_eq!(
        refused(&dir.0, &library, &frame(&transcript, &built.contents)),
        LibraryError::VerificationFailed
    );
}

#[test]
fn an_official_claim_without_a_valid_signature_is_refused() {
    let dir = test_dir("hostile-unsigned");
    let library = library(&dir.0);
    let mut label = label("moon", 1);
    label.origin = Origin::Official {
        publisher: "foundation".into(),
    };
    let built = article_pack(&label, vec![(base_article(1), vec![])], vec![]).unwrap();
    assert_eq!(
        refused(&dir.0, &library, &built.bytes(None).unwrap()),
        LibraryError::UnsignedOfficialPack
    );
    // Signed with a key the app does not pin.
    assert_eq!(
        refused(&dir.0, &library, &built.bytes(Some(&[9; 32])).unwrap()),
        LibraryError::VerificationFailed
    );
    // A custom pack carrying a signature is not a custom pack.
    let mut custom = moon_pack().bytes(None).unwrap();
    let at = 12 + u32::from_be_bytes(custom[8..12].try_into().unwrap()) as usize;
    custom[at] = 1;
    custom.splice(at + 1..at + 1, [0x5a; 72]);
    assert_eq!(
        refused(&dir.0, &library, &custom),
        LibraryError::VerificationFailed
    );
}

#[test]
fn garbage_shards_and_record_tables_with_valid_digests_are_refused() {
    let dir = test_dir("hostile-garbage");
    let library = library(&dir.0);
    let built = moon_pack();
    for index in 0..built.contents.len() {
        let bytes = edited(&built, |manifest, contents| {
            let garbage = vec![0xa5; contents[index].1.len()];
            let object = manifest
                .objects
                .iter_mut()
                .find(|o| o.path == contents[index].0)
                .unwrap();
            object.sha256 = sha(&garbage);
            contents[index].1 = garbage;
        });
        assert_eq!(
            refused(&dir.0, &library, &bytes),
            LibraryError::VerificationFailed
        );
    }
    // An article whose frame is valid but disagrees with its record.
    let mut renamed = base_article(1);
    renamed.title = "Sun".into();
    let other = article_pack(&label("moon", 1), vec![(renamed, vec![])], vec![]).unwrap();
    let bytes = edited(&built, |manifest, contents| {
        let shard = other.contents[0].1.clone();
        manifest.objects[0].sha256 = sha(&shard);
        manifest.objects[0].bytes = shard.len() as u64;
        contents[0].1 = shard;
    });
    assert_eq!(
        refused(&dir.0, &library, &bytes),
        LibraryError::VerificationFailed
    );
}

#[test]
fn images_that_are_not_their_declared_type_are_refused() {
    let dir = test_dir("hostile-images");
    let library = library(&dir.0);
    let html = b"<html><script>alert(1)</script></html>".to_vec();
    let jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16, b'J', b'F', b'I', b'F', 0, 1];
    let mut huge = png();
    // A 32×32 PNG header rewritten to claim 100000×100000 pixels.
    huge[16..20].copy_from_slice(&100_000u32.to_be_bytes());
    huge[20..24].copy_from_slice(&100_000u32.to_be_bytes());
    let svg_script =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec();
    let svg_handler =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"><rect/></svg>".to_vec();
    let cases: Vec<(&str, Vec<u8>, &str)> = vec![
        ("image/svg+xml", png(), "a PNG declared as SVG"),
        ("image/png", blue_svg(), "an SVG declared as PNG"),
        ("image/png", html.clone(), "HTML declared as PNG"),
        ("image/gif", html, "HTML declared as GIF"),
        ("image/png", jpeg, "a JPEG declared as PNG"),
        ("image/png", huge, "a gigapixel canvas"),
        ("image/tiff", png(), "an unknown type"),
        ("text/html", png(), "not an image type"),
        ("image/svg+xml", svg_script, "SVG with a script"),
        ("image/svg+xml", svg_handler, "SVG with an event handler"),
    ];
    for (mime, bytes, name) in cases {
        let raw = with_images(volume_of(vec![("image/png", png())]), vec![(mime, bytes)]);
        let error = refused(&dir.0, &library, &edited(&raw, |_, _| {}));
        assert!(
            matches!(
                error,
                LibraryError::MediaInvalid | LibraryError::VerificationFailed
            ),
            "{name}: {error:?}"
        );
    }
    // A malformed or incomplete image index, with valid digests.
    let built = volume_of(vec![("image/png", png())]);
    // with_images frames an honest volume exactly as the builder does.
    assert_eq!(
        with_images(
            volume_of(vec![("image/png", png())]),
            vec![("image/png", png())]
        )
        .bytes(None)
        .unwrap(),
        built.bytes(None).unwrap()
    );
    for index in [b"not json".to_vec(), b"{\"images\":[]}".to_vec()] {
        let bytes = edited(&built, |manifest, contents| {
            let at = contents
                .iter()
                .position(|(p, _)| p == "image-index.json")
                .unwrap();
            manifest.objects[at].sha256 = sha(&index);
            manifest.objects[at].bytes = index.len() as u64;
            contents[at].1 = index.clone();
        });
        let error = refused(&dir.0, &library, &bytes);
        assert!(
            matches!(
                error,
                LibraryError::MediaInvalid | LibraryError::VerificationFailed
            ),
            "{error:?}"
        );
    }
    // The control: the same volume, honest, installs.
    try_install(&library, &built.bytes(None).unwrap()).unwrap();
}

#[test]
fn hostile_article_html_is_sanitised_and_too_complex_html_is_refused() {
    let dir = test_dir("hostile-html");
    let library = library(&dir.0);
    let mut hostile = base_article(1);
    hostile.rendered_html = concat!(
        "<article><p>The Moon.</p>",
        "<script>alert(1)</script>",
        "<img src=x onerror=\"alert(2)\">",
        "<a href=\"javascript:alert(3)\">click</a>",
        "<iframe src=\"https://evil.example\"></iframe>",
        "<form action=\"https://evil.example\"><input></form>",
        "<a href=\"./../../../etc/passwd\">up</a>",
        "</article>"
    )
    .into();
    let built = article_pack(&label("moon", 1), vec![(hostile, vec![])], vec![]).unwrap();
    try_install(&library, &built.bytes(None).unwrap()).unwrap();
    let page = library.open_page("enwiki".into(), 1).unwrap().unwrap();
    for banned in [
        "<script",
        "onerror",
        "javascript:",
        "<iframe",
        "<form",
        "evil.example",
    ] {
        assert!(
            !page.html.contains(banned),
            "{banned} survived: {}",
            page.html
        );
    }
    assert!(page.attribution_html.contains("CC BY-SA 4.0"));

    let mut deep = base_article(2);
    deep.rendered_html = "<div>".repeat(100_000);
    let built = article_pack(&label("deep", 1), vec![(deep, vec![])], vec![]).unwrap();
    assert_eq!(
        refused(&dir.0, &library, &built.bytes(None).unwrap()),
        LibraryError::ArticleTooComplex
    );
}

#[test]
fn hostile_titles_cannot_navigate_outside_the_library() {
    let dir = test_dir("hostile-titles");
    let library = library(&dir.0);
    try_install(&library, &moon_pack().bytes(None).unwrap()).unwrap();
    for title in [
        "../Moon",
        "/etc/passwd",
        "Moon\0",
        "",
        "javascript:alert(1)",
    ] {
        assert!(
            matches!(
                library.open_reader_title("enwiki".into(), title.into(), false),
                Err(LibraryError::InvalidInput) | Ok(None)
            ),
            "{title:?}"
        );
    }
    assert!(library
        .open_reader_title("enwiki".into(), "Moon".into(), false)
        .unwrap()
        .is_some());
    for digest in ["../x", "packs/x", &"A".repeat(64)] {
        assert_eq!(
            library.remove_pack(digest.to_string()),
            Err(LibraryError::InvalidInput)
        );
    }
}

/// Throwaway publisher key for the signed attacks; never pinned.
const SECRET: [u8; 32] = [7; 32];

fn test_keyring() -> Vec<TrustedKey> {
    vec![TrustedKey {
        publisher: "foundation",
        public_key: wiki_pack_format::signature::public_key(&SECRET),
        valid_from: "20260101",
        valid_until: None,
        revoked: false,
    }]
}

fn official(label: &PackLabel) -> PackLabel {
    PackLabel {
        origin: Origin::Official {
            publisher: "foundation".into(),
        },
        ..label.clone()
    }
}

fn store_install(library: &Library, bytes: &[u8], max: u64) -> Result<(), StoreError> {
    library.install(bytes, max, |_| true).map(|_| ())
}

#[test]
fn a_signature_never_excuses_tampering_size_or_hostile_content() {
    let dir = test_dir("hostile-signed");
    let library = Library::open(&dir.0.join("library"), &test_keyring()).unwrap();
    let pack = article_pack(
        &official(&label("moon", 1)),
        vec![(base_article(1), vec![])],
        vec![],
    )
    .unwrap();
    let signed = pack.bytes(Some(&SECRET)).unwrap();

    // Tampered object bytes under a valid signature.
    let mut tampered = signed.clone();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(store_install(&library, &tampered, u64::MAX).is_err());
    // Larger than the caller allows.
    assert!(store_install(&library, &signed, signed.len() as u64 - 1).is_err());
    // A signed volume with an image that is not what it says.
    let mut volume_label = official(&label("moon-images", 1));
    volume_label.lineage = "enwiki/images/moon".into();
    let honest = image_volume(&volume_label, vec![("image/png".into(), png())]).unwrap();
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>".to_vec();
    let hostile_volume = BuiltPack {
        manifest: honest.manifest.clone(),
        contents: vec![],
    };
    let hostile_volume = with_images(hostile_volume, vec![("image/svg+xml", svg)]);
    assert!(matches!(
        store_install(
            &library,
            &hostile_volume.bytes(Some(&SECRET)).unwrap(),
            u64::MAX
        ),
        Err(StoreError::BadImage(_))
    ));
    // A signature of another pack is not this pack's signature.
    let other = article_pack(
        &official(&label("sun", 1)),
        vec![(base_article(2), vec![])],
        vec![],
    )
    .unwrap()
    .bytes(Some(&SECRET))
    .unwrap();
    let signature_at =
        |bytes: &[u8]| 12 + u32::from_be_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let (from, to) = (signature_at(&other), signature_at(&signed));
    let mut swapped = signed.clone();
    swapped[to..to + 73].copy_from_slice(&other[from..from + 73]);
    assert!(matches!(
        store_install(&library, &swapped, u64::MAX),
        Err(StoreError::Signature(_))
    ));
    assert!(library.packs().unwrap().is_empty());

    // The control installs as official, and its HTML is still sanitised.
    let mut hostile = base_article(3);
    hostile.rendered_html = "<p>Moon</p><script>alert(1)</script>".into();
    let html_pack = article_pack(
        &official(&label("moon", 1)),
        vec![(hostile, vec![])],
        vec![],
    )
    .unwrap()
    .bytes(Some(&SECRET))
    .unwrap();
    let installed = library.install(&html_pack[..], u64::MAX, |_| true).unwrap();
    assert_eq!(installed.publisher.as_deref(), Some("foundation"));
    let article = library.article("enwiki", 3).unwrap().unwrap();
    let sources = wiki_source::reader_document::PackImageSources::for_article(
        &article,
        wiki_source::reader_document::READER_IMAGE_BASE,
    );
    let html =
        wiki_source::reader_document::sanitize_pack_article_html(&article.rendered_html, &sources);
    assert!(!html.contains("<script"));
}

#[test]
fn a_pack_larger_than_the_caller_allows_is_stopped() {
    let dir = test_dir("hostile-quota");
    let library = library(&dir.0);
    let bytes = moon_pack().bytes(None).unwrap();
    let error = library
        .install_pack_stream(
            Arc::new(BytesSource(Mutex::new((bytes.clone(), 0)))),
            Arc::new(Reviewer::default()),
            bytes.len() as u64 / 2,
        )
        .unwrap_err();
    assert_eq!(error, LibraryError::VerificationFailed);
    assert!(library.list_packs().unwrap().is_empty());
    assert!(files_under(&dir.0.join("library").join("library")).is_empty());
}

#[test]
fn a_failing_pack_source_is_a_typed_error_and_leaves_no_residue() {
    struct Failing(Mutex<usize>);
    impl PackSource for Failing {
        fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError> {
            let mut calls = self.0.lock().unwrap();
            *calls += 1;
            if *calls > 1 {
                return Err(LibraryError::SourceFailed);
            }
            let bytes = moon_pack().bytes(None).unwrap();
            Ok(bytes[..(max_bytes as usize).min(40)].to_vec())
        }
    }
    let dir = test_dir("hostile-source");
    let library = library(&dir.0);
    let error = library
        .install_pack_stream(
            Arc::new(Failing(Mutex::new(0))),
            Arc::new(Reviewer::default()),
            1 << 20,
        )
        .unwrap_err();
    assert!(
        matches!(
            error,
            LibraryError::SourceFailed | LibraryError::VerificationFailed
        ),
        "{error:?}"
    );
    assert!(files_under(&dir.0.join("library").join("library")).is_empty());
}

#[test]
fn a_declined_pack_is_never_read_past_its_header() {
    let dir = test_dir("hostile-declined");
    let library = library(&dir.0);
    let bytes = moon_pack().bytes(None).unwrap();
    let reviewer = Arc::new(Reviewer {
        decline: true,
        ..Default::default()
    });
    let error = library
        .install_pack_stream(
            Arc::new(BytesSource(Mutex::new((bytes.clone(), 0)))),
            reviewer.clone(),
            bytes.len() as u64,
        )
        .unwrap_err();
    assert_eq!(error, LibraryError::ConfirmationRequired);
    let seen = reviewer.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].kind, wiki_ffi::android::PackKind::Articles);
    assert_eq!(
        seen[0].trust,
        wiki_ffi::android::PackTrust::CustomIntegrityVerified
    );
    assert!(files_under(&dir.0.join("library").join("library")).is_empty());
}
