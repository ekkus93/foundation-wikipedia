//! REM-008.4: a data directory holding what an upgraded install really has
//! — a pack in the format before ADR 0012 (laid out as that format's
//! installer left it), a save in the old per-folder layout, and packs in the v2
//! format that overlap. Old packs and v2 packs are removed in either order,
//! the directory is moved, and everything kept still reads offline.

mod support;

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use support::{article, build_pack_of, install, test_dir};
use wiki_ffi::android::OfflineLibrary;
use wiki_model::{Article, MediaAsset};
use wiki_pack_builder::public_dump_pack::{write_dump_pack, DumpMediaStore, DumpPackIdentity};
use wiki_store::saved_articles;

fn image(seed: u8) -> Vec<u8> {
    let mut bytes = support::RED_PNG.to_vec();
    // Bytes after IEND: still the same picture, a different digest.
    bytes.push(seed);
    bytes
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn with_image(mut article: Article, bytes: &[u8]) -> Article {
    let name = digest(bytes);
    article.rendered_html = format!(
        "<p>{} text.</p><p><img src=\"https://upload.wikimedia.org/wikipedia/commons/a/ab/{name}.png\"></p>",
        article.title
    );
    article.media = vec![MediaAsset {
        source_url: format!("https://upload.wikimedia.org/wikipedia/commons/a/ab/{name}.png"),
        mime_type: "image/png".into(),
        sha256: Some(name),
        license: "CC0".into(),
        creator: "Synthetic".into(),
        attribution: "Synthetic, CC0".into(),
        is_av_preview: false,
        derivation: None,
    }];
    article
}

fn media_store(dir: &Path, images: &[&[u8]]) -> DumpMediaStore {
    let media = DumpMediaStore::create(dir).unwrap();
    for bytes in images {
        std::fs::write(media.path().join(digest(bytes)), bytes).unwrap();
    }
    media
}

fn open(data: &Path) -> std::sync::Arc<OfflineLibrary> {
    OfflineLibrary::new(data.to_string_lossy().into_owned()).unwrap()
}

/// The saved article and its image, as the reader gets them.
fn assert_save_reads(library: &OfflineLibrary, shared: &[u8]) {
    assert_eq!(library.list_saved_articles().unwrap().len(), 1);
    let page = library.open_page("enwiki".into(), 100).unwrap().unwrap();
    assert_eq!(page.title, "Keepsake");
    let read = library.read_image(digest(shared)).unwrap().unwrap();
    assert_eq!(read.bytes, shared);
    assert!(library
        .search("Keepsake".into(), 10)
        .unwrap()
        .iter()
        .any(|hit| hit.page_id == 100));
}

fn assert_page(library: &OfflineLibrary, page_id: u64, title: &str, present: bool) {
    let page = library.open_page("enwiki".into(), page_id).unwrap();
    assert_eq!(page.is_some(), present, "{title}");
    let found = library
        .search(title.into(), 10)
        .unwrap()
        .iter()
        .any(|hit| hit.page_id == page_id);
    assert_eq!(found, present, "search for {title}");
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Lay out a built pack as the installer of the format before ADR 0012 left
/// it: its objects under `snapshots/<pack_id>/`, its images moved into the
/// shared directory, and the installer's record beside them. The apps only
/// offer such a pack for removal, so nothing writes this layout any more.
fn install_old_format(data: &Path, pack: &Path) {
    let snapshots = data.join("snapshots");
    let mut private = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
    private.create(&snapshots).unwrap();
    let mut input = std::fs::File::open(pack).unwrap();
    let (manifest, staged) =
        wiki_pack_format::stage::stage_container(&mut input, &snapshots, "old-format").unwrap();
    let images: Vec<_> = manifest
        .objects
        .iter()
        .filter(|object| object.path.starts_with("media/") && object.path != "media/index.json")
        .collect();
    assert!(!images.is_empty());
    for object in images {
        let name = &object.sha256;
        let shared = data.join("shared-images").join(&name[..2]);
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::rename(staged.join(&object.path), shared.join(name)).unwrap();
    }
    std::fs::write(staged.join("manifest.json"), b"{}").unwrap();
}

/// Lay out the upgraded data directory: the old pack and the old save.
fn old_install(work: &Path, data: &Path, shared: &[u8], old_only: &[u8]) {
    let media = media_store(&work.join("old-media"), &[shared, old_only]);
    let old_articles = vec![
        with_image(article(200, "Relic", "Relic text."), shared),
        with_image(article(201, "Fossil", "Fossil text."), old_only),
    ];
    let path: PathBuf = work.join("old.wpack");
    write_dump_pack(
        &old_articles,
        &media,
        &DumpPackIdentity {
            pack_id: "old-format",
            project: "enwiki",
            generation: "2026-11-01",
            inventory_sha256: &"ab".repeat(32),
            definition_sha256: &"cd".repeat(32),
            definition_id: "old_format",
        },
        &work.join("old-tree"),
        &mut std::fs::File::create(&path).unwrap(),
    )
    .unwrap();
    install_old_format(data, &path);
    saved_articles::save_article(
        data,
        &with_image(article(100, "Keepsake", "Keepsake text."), shared),
        media.path(),
        1_700_000_000,
    )
    .unwrap();
}

#[test]
fn old_and_new_packs_and_saves_survive_removals_in_either_order_and_a_move() {
    let shared = image(1);
    let old_only = image(2);
    for (legacy_first, first_pack) in [(true, 0), (true, 1), (false, 0), (false, 1)] {
        let at = format!("old packs removed first: {legacy_first}; pack {first_pack} first");
        let work = test_dir("rem008-mixed");
        let data = work.0.join("data");
        std::fs::create_dir_all(&data).unwrap();
        old_install(&work.0, &data, &shared, &old_only);

        // Opening moves the save in; the old pack is only offered for
        // removal, never read.
        let library = open(&data);
        assert!(library.has_legacy_packs(), "{at}");
        assert!(!data.join("saved").join("enwiki.100").exists(), "{at}");
        assert_save_reads(&library, &shared);
        assert_page(&library, 200, "Relic", false);
        // Two v2 packs sharing an article.
        let cell = article(12, "Cell", "Cell text.");
        let packs = [
            build_pack_of(
                &work.0,
                "alpha",
                vec![cell.clone(), article(13, "Amoeba", "Amoeba text.")],
            ),
            build_pack_of(
                &work.0,
                "beta",
                vec![cell, article(14, "Bacterium", "Bacterium text.")],
            ),
        ]
        .map(|path| install(&library, &path).unwrap().digest);
        assert_eq!(library.list_packs().unwrap().len(), 2);

        if legacy_first {
            library.remove_legacy_packs().unwrap();
        }
        let own = [(13, "Amoeba"), (14, "Bacterium")];
        let second_pack = 1 - first_pack;
        library.remove_pack(packs[first_pack].clone()).unwrap();
        assert_page(&library, 12, "Cell", true);
        assert_page(&library, own[first_pack].0, own[first_pack].1, false);
        assert_page(&library, own[second_pack].0, own[second_pack].1, true);
        assert_save_reads(&library, &shared);
        if !legacy_first {
            assert!(library.has_legacy_packs(), "{at}");
            library.remove_legacy_packs().unwrap();
        }
        assert!(!library.has_legacy_packs(), "{at}");
        assert_page(&library, 12, "Cell", true);
        assert_save_reads(&library, &shared);
        drop(library);

        // Move the whole directory and reopen it, with no network.
        let moved = work.0.join("moved");
        copy_tree(&data, &moved);
        std::fs::remove_dir_all(&data).unwrap();
        let library = open(&moved);
        assert!(!library.has_legacy_packs(), "{at}");
        assert_save_reads(&library, &shared);
        assert_page(&library, 12, "Cell", true);
        assert_page(&library, own[second_pack].0, own[second_pack].1, true);

        library.remove_pack(packs[second_pack].clone()).unwrap();
        assert_page(&library, 12, "Cell", false);
        assert!(library.list_packs().unwrap().is_empty(), "{at}");
        assert_save_reads(&library, &shared);
        drop(library);
        assert_save_reads(&open(&moved), &shared);
    }
}
