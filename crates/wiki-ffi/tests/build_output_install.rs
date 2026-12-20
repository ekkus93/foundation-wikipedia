//! REM-002.5: what a build finishes with — more than one article pack plus
//! an image volume — installs through the library both apps use
//! (`OfflineLibrary`; the desktop app wraps the same one), survives a
//! restart (a new `OfflineLibrary` on the same folder), and searches and
//! renders offline from every pack. A corrupt volume is refused without
//! touching the article packs, and a build that cannot finish offers
//! nothing.
//!
//! Single-pack parity of the CLI and the app's build jobs, interrupted jobs
//! and a missing volume are covered by `public_dump_pack` tests in
//! `wiki-pack-builder` and by `offline_matrix.rs`. A build job and the CLI
//! both finish through `build_output::complete`, so the multi-pack set is
//! made here with `complete_with` (the same code, a small pack size) and
//! checked to be reproducible.

mod support;

use std::path::{Path, PathBuf};

use support::{article, test_dir};
use wiki_ffi::android::{ArticlePage, OfflineLibrary, PackKind};
use wiki_pack_builder::build_output::{complete_with, BuildOutput};
use wiki_pack_builder::pack_build::{DumpSource, PackDefinition, DEFINITION_SCHEMA};
use wiki_pack_builder::public_dump_pack::{
    render_dump_article, write_dump_pack, DumpMediaStore, DumpPackIdentity, DumpSelection,
};
use wiki_source::media_download::MediaFileTransport;
use wiki_source::online_fetch::MediaWikiTransport;
use wiki_source::public_dump_page_meta::PublicDumpPage;

const HYPOTENUSE_PARSE: &str =
    include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.parse.json");
const HYPOTENUSE_IMAGES: &str =
    include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.images.json");
const SVGS: [(&str, &[u8]); 3] = [
    (
        "Hypotenuse.svg",
        include_bytes!("../../../fixtures/wikimedia/commonswiki/Hypotenuse.svg"),
    ),
    (
        "Pythagorean.svg",
        include_bytes!("../../../fixtures/wikimedia/commonswiki/Pythagorean.svg"),
    ),
    (
        "Trigono_sine_en2.svg",
        include_bytes!("../../../fixtures/wikimedia/commonswiki/Trigono_sine_en2.svg"),
    ),
];

/// Replays the recorded Hypotenuse replies (as `offline_matrix.rs` does).
struct Replay;

impl MediaWikiTransport for Replay {
    type Error = String;
    fn get(&mut self, url: &str, _max: usize) -> Result<Vec<u8>, String> {
        if url.contains("action=parse") {
            Ok(HYPOTENUSE_PARSE.as_bytes().to_vec())
        } else if url.contains("prop=imageinfo") {
            Ok(HYPOTENUSE_IMAGES.as_bytes().to_vec())
        } else {
            Err(format!("unexpected request {url}"))
        }
    }
}

impl MediaFileTransport for Replay {
    type Error = String;
    fn get_media(&mut self, url: &str, accept: &str, _max: usize) -> Result<Vec<u8>, String> {
        if accept == "image/svg+xml" {
            let name = url.rsplit('/').next().unwrap();
            return SVGS
                .iter()
                .find(|(file, _)| *file == name)
                .map(|(_, bytes)| bytes.to_vec())
                .ok_or_else(|| format!("no recorded original {url}"));
        }
        Ok(support::RED_PNG.to_vec())
    }
}

fn definition() -> PackDefinition {
    PackDefinition {
        schema: DEFINITION_SCHEMA,
        definition_id: "multi_output".into(),
        pack_id: "multi-output".into(),
        name: "multi-output".into(),
        project: "enwiki".into(),
        language: "en".into(),
        source: DumpSource {
            generation: "2026-11-01".into(),
            inventory_sha256: "ab".repeat(32),
            member: "enwiki-20261101-pages-articles.xml.bz2".into(),
            member_sha256: "ef".repeat(32),
        },
        include: Vec::new(),
        exclude: Vec::new(),
        categories: None,
        image_width: None,
    }
}

/// (page ID, title, a word only that article holds)
const TEXT_ARTICLES: [(u64, &str, &str); 7] = [
    (11, "Aardvark", "termites"),
    (12, "Bobbin", "spindle"),
    (13, "Cormorant", "fishing"),
    (14, "Dulcimer", "hammered"),
    (15, "Egret", "plumage"),
    (16, "Fjord", "glacial"),
    (17, "Gazebo", "pavilion"),
];

/// The builder's verified single pack: Hypotenuse with its three images and
/// seven text-only articles.
fn built_pack(dir: &Path) -> PathBuf {
    let mut media = DumpMediaStore::create(&dir.join("media")).unwrap();
    let hypotenuse = render_dump_article(
        &mut Replay,
        "enwiki",
        "en",
        &DumpSelection {
            page: PublicDumpPage {
                page_id: 251366,
                title: "Hypotenuse".into(),
                namespace: 0,
                revision_id: 1383416967,
                timestamp: "2026-11-02T15:48:37Z".into(),
                redirect_target: None,
            },
            aliases: Vec::new(),
        },
        &mut media,
        None,
    )
    .unwrap();
    let mut articles = vec![hypotenuse];
    for (page_id, title, word) in TEXT_ARTICLES {
        articles.push(article(
            page_id,
            title,
            &format!("{title} is described by the word {word}."),
        ));
    }
    articles.sort_by_key(|article| article.key.page_id);
    let path = dir.join("multi-output.wpack");
    let mut out = std::fs::File::create(&path).unwrap();
    write_dump_pack(
        &articles,
        &media,
        &DumpPackIdentity {
            pack_id: "multi-output",
            project: "enwiki",
            generation: "2026-11-01",
            inventory_sha256: &"ab".repeat(32),
            definition_sha256: &"cd".repeat(32),
            definition_id: "multi_output",
        },
        &dir.join("tree"),
        &mut out,
    )
    .unwrap();
    path
}

/// Finish `built` into `dir/name` with two articles to a pack.
fn finish(dir: &Path, built: &Path, name: &str) -> (PathBuf, Vec<BuildOutput>) {
    let folder = dir.join(name);
    let outputs = complete_with(&definition(), built, &folder, 2).unwrap();
    (folder, outputs)
}

fn article_files(outputs: &[BuildOutput]) -> Vec<&BuildOutput> {
    outputs
        .iter()
        .filter(|output| output.kind == "articles")
        .collect()
}

fn open_titled(library: &OfflineLibrary, title: &str) -> ArticlePage {
    let hit = library
        .search(title.to_owned(), 10)
        .unwrap()
        .into_iter()
        .find(|hit| hit.title == title)
        .unwrap_or_else(|| panic!("search did not list {title}"));
    library
        .open_page(hit.project, hit.page_id)
        .unwrap()
        .unwrap_or_else(|| panic!("{title} did not open"))
}

/// Every article of the build, found by title and by a word in its body,
/// and opened, from whichever pack holds it.
fn assert_every_article_reads(library: &OfflineLibrary) {
    for (_, title, word) in TEXT_ARTICLES {
        let page = open_titled(library, title);
        assert!(page.html.contains(word), "{title}: {}", page.html);
        let by_body = library.search(word.to_owned(), 5).unwrap();
        assert!(
            by_body.iter().any(|hit| hit.title == title),
            "searching {word:?} did not find {title}"
        );
    }
    open_titled(library, "Hypotenuse");
}

#[test]
fn a_multi_pack_build_installs_restarts_and_reads_offline() {
    let dir = test_dir("rem002-5-multi");
    let built = built_pack(&dir.0);
    let (folder, outputs) = finish(&dir.0, &built, "set-a");

    // More than one article pack, one image volume, volumes first, and no
    // file in the folder that is not listed.
    let articles = article_files(&outputs);
    assert!(articles.len() >= 2, "{outputs:?}");
    assert_eq!(outputs.iter().filter(|o| o.kind == "images").count(), 1);
    assert_eq!(outputs[0].kind, "images", "volumes install first");
    assert_eq!(
        articles.iter().map(|o| o.articles).sum::<u64>(),
        1 + TEXT_ARTICLES.len() as u64,
        "every article is in exactly one pack"
    );
    let mut listed: Vec<_> = outputs.iter().map(|o| o.file.clone()).collect();
    let mut on_disk: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    listed.sort();
    on_disk.sort();
    assert_eq!(listed, on_disk);

    // Install every output through the public library API.
    let library = support::library(&dir.0);
    for output in &outputs {
        let pack = support::install(&library, &folder.join(&output.file)).unwrap();
        assert_eq!(pack.digest, output.digest, "{}", output.file);
    }
    let installed = library.list_packs().unwrap();
    assert_eq!(installed.len(), outputs.len());
    assert_eq!(
        installed
            .iter()
            .filter(|p| p.kind == PackKind::Articles)
            .count(),
        articles.len()
    );
    assert_every_article_reads(&library);
    let figures = open_titled(&library, "Hypotenuse");
    assert!(figures.unavailable_images.is_empty());
    assert_eq!(figures.images.len(), 3);

    // Restart: a new library on the same folder sees the same packs and
    // reads the same pages, offline.
    let before: Vec<_> = installed.iter().map(|p| p.digest.clone()).collect();
    let page_before = open_titled(&library, "Hypotenuse").html;
    drop(library);
    let library = support::library(&dir.0);
    let after: Vec<_> = library
        .list_packs()
        .unwrap()
        .iter()
        .map(|p| p.digest.clone())
        .collect();
    assert_eq!(after.len(), before.len());
    for digest in &before {
        assert!(after.contains(digest), "{digest} lost over a restart");
    }
    assert_every_article_reads(&library);
    assert_eq!(open_titled(&library, "Hypotenuse").html, page_before);

    // Equivalent builds are the same set: finishing the same built pack
    // again (as the CLI and an app job both do) gives the same names,
    // digests and bytes.
    let (again, repeated) = finish(&dir.0, &built, "set-b");
    assert_eq!(outputs, repeated);
    for output in &outputs {
        assert_eq!(
            std::fs::read(folder.join(&output.file)).unwrap(),
            std::fs::read(again.join(&output.file)).unwrap(),
            "{}",
            output.file
        );
    }
}

#[test]
fn a_corrupt_volume_is_refused_and_the_article_packs_stay_readable() {
    let dir = test_dir("rem002-5-corrupt");
    let built = built_pack(&dir.0);
    let (folder, outputs) = finish(&dir.0, &built, "set");
    let volume = outputs.iter().find(|o| o.kind == "images").unwrap();
    let volume_path = folder.join(&volume.file);

    // Flip one byte in the middle of the volume.
    let mut bytes = std::fs::read(&volume_path).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x01;
    std::fs::write(&volume_path, bytes).unwrap();

    let library = support::library(&dir.0);
    let mut refused = 0;
    for output in &outputs {
        let result = support::install(&library, &folder.join(&output.file));
        if output.kind == "images" {
            assert!(result.is_err(), "the corrupt volume installed");
            refused += 1;
        } else {
            result.unwrap();
        }
    }
    assert_eq!(refused, 1);
    let articles = article_files(&outputs).len();
    let check = |library: &OfflineLibrary| {
        let packs = library.list_packs().unwrap();
        assert_eq!(packs.len(), articles, "only the article packs: {packs:?}");
        assert!(packs.iter().all(|p| p.kind == PackKind::Articles));
        assert_every_article_reads(library);
        // The text and notes are there; the figures wait for their volume.
        let page = open_titled(library, "Hypotenuse");
        assert!(!page.unavailable_images.is_empty());
        assert!(page.html.contains("foundation-image-unavailable"));
        assert!(page
            .html
            .contains("It is always the longest side of the triangle."));
    };
    check(&library);

    // Nothing half-installed after a restart, and the intact volume then
    // installs and draws the figures.
    drop(library);
    let library = support::library(&dir.0);
    check(&library);
    let (_, good) = finish(&dir.0, &built, "set-good");
    assert_eq!(good, outputs, "the rebuilt volume is the one that was cut");
    support::install(&library, &dir.0.join("set-good").join(&volume.file)).unwrap();
    let page = open_titled(&library, "Hypotenuse");
    assert!(page.unavailable_images.is_empty());
    assert_eq!(page.images.len(), 3);
}

#[test]
fn a_build_that_cannot_finish_offers_nothing_to_install() {
    let dir = test_dir("rem002-5-incomplete");
    let built = built_pack(&dir.0);

    // A built pack that is missing, and one cut short: no folder, and no
    // partial folder left beside it.
    let cut = dir.0.join("cut.wpack");
    let bytes = std::fs::read(&built).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    for (name, source) in [("missing", dir.0.join("absent.wpack")), ("cut", cut)] {
        let folder = dir.0.join(name);
        assert!(
            complete_with(&definition(), &source, &folder, 2).is_err(),
            "{name}"
        );
        assert!(!folder.exists(), "{name}: a folder was offered");
        assert!(!dir.0.join(format!(".{name}.part")).exists(), "{name}");
    }

    // A destination that exists is never written into.
    let taken = dir.0.join("taken");
    std::fs::create_dir(&taken).unwrap();
    assert!(complete_with(&definition(), &built, &taken, 2).is_err());
    assert_eq!(std::fs::read_dir(&taken).unwrap().count(), 0);
}
