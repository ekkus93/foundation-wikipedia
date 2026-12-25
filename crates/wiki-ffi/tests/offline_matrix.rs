//! QA-003: the offline regression matrix. Pinned real Wikipedia revisions
//! (committed fixtures, embedded in this test binary so it also runs on an
//! Android device) are built into packs with the pack builder's own
//! rendering pipeline, then installed, searched and opened through the
//! library object both apps use, with no network.
//!
//! Article kinds: short with images (Hypotenuse), long with maths and
//! tables (Fourier transform), tables (Recursion), science (Electron),
//! maths (Euler's identity), a redirect (Pythagoras' theorem), a
//! disambiguation page (Mercury), and non-English Unicode (Russian
//! Гипотенуза, Japanese 潮汐).
//!
//! The builder's verified pack is finished as every build is finished
//! (`build_output::complete`, used by build jobs and the CLI build): the
//! installable article pack and image volumes (ADR 0012), then installed
//! through the library's public API. No test-only conversion is used.
//!
//! Failures: a damaged installed pack, an interrupted pack install, packs
//! of a newer and of a retired format, and links to articles that are not
//! installed while offline.
//!
//! REM-010.3: exact pinned revisions, every footnote and image credit, an
//! article pack installed before its image volume (whose download is first
//! cut off, with the library reopened as after a kill), and a newer copy of an
//! article in a second pack (read while installed, fallen back from when
//! removed).

mod support;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use sha2::{Digest, Sha256};
use support::{test_dir, RED_PNG};
use wiki_ffi::android::{
    ArticlePage, InstallReviewer, LibraryError, OfflineLibrary, PackReview, PackSource,
};
use wiki_model::{Article, ArticleKey, BlockContent, Section};
use wiki_pack_builder::build_output::complete;
use wiki_pack_builder::pack_build::{DumpSource, PackDefinition, DEFINITION_SCHEMA};
use wiki_pack_builder::public_dump_pack::{
    render_dump_article, write_dump_pack, DumpMediaStore, DumpPackIdentity, DumpSelection,
};
use wiki_pack_format::v2::container::read_header;
use wiki_pack_format::v2::manifest::{PackKind, ARTICLE_SHARD};
use wiki_source::media_download::MediaFileTransport;
use wiki_source::online_article::{parse_rendered_revision_with_source, OnlineRevision};
use wiki_source::online_fetch::MediaWikiTransport;
use wiki_source::public_dump_page_meta::PublicDumpPage;
use wiki_source::rendered_article::{assemble_article, extract_rendered_article};

/// One pinned revision: the stored fixture bytes and its provenance sidecar.
struct Fixture {
    stored: &'static [u8],
    sidecar: &'static str,
}

macro_rules! fixture {
    ($path:literal) => {
        Fixture {
            stored: include_bytes!(concat!("../../../fixtures/wikimedia/", $path)),
            sidecar: include_str!(concat!(
                "../../../fixtures/wikimedia/",
                $path,
                ".provenance.json"
            )),
        }
    };
}

const HYPOTENUSE_PARSE: &str =
    include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.parse.json");
const HYPOTENUSE_IMAGES: &str =
    include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.images.json");
const REDIRECT: &str = include_str!(
    "../../../fixtures/wikimedia/enwiki/qa003/pythagoras-theorem-redirect-777934417.query.json"
);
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

fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The sidecar's pinned revision, after checking the stored and decoded
/// bytes against its digests.
fn pinned(fixture: &Fixture) -> (OnlineRevision, String) {
    let sidecar: Value = serde_json::from_str(fixture.sidecar).unwrap();
    let text = |name: &str| sidecar[name].as_str().unwrap().to_owned();
    assert_eq!(hex(fixture.stored), text("sha256"));
    let mut body = Vec::new();
    zstd::stream::read::Decoder::new(fixture.stored)
        .unwrap()
        .take(16 << 20)
        .read_to_end(&mut body)
        .unwrap();
    assert_eq!(hex(&body), text("content_sha256"));
    let revision = OnlineRevision {
        key: ArticleKey {
            project: text("project"),
            page_id: sidecar["page_id"].as_u64().unwrap(),
        },
        title: text("title"),
        namespace: 0,
        revision_id: sidecar["revision_id"].as_u64().unwrap(),
        timestamp: text("timestamp"),
    };
    (revision, String::from_utf8(body).unwrap())
}

fn strip_media(sections: &mut [Section]) {
    for section in sections {
        section
            .blocks
            .retain(|block| !matches!(block.content, BlockContent::Media { .. }));
        strip_media(&mut section.subsections);
    }
}

/// A pinned revision rendered as the builder renders it. Only Hypotenuse
/// has recorded image metadata, so the other articles are packed without
/// their images (their figures must then show no remote image).
fn text_article(fixture: &Fixture, language: &str, aliases: &[String]) -> Article {
    let (revision, body) = pinned(fixture);
    let (rendered, raw) = parse_rendered_revision_with_source(&body, &revision).unwrap();
    let mut extracted = extract_rendered_article(&raw).unwrap();
    extracted
        .lead
        .retain(|block| !matches!(block.content, BlockContent::Media { .. }));
    strip_media(&mut extracted.sections);
    extracted.images.clear();
    let mut article =
        assemble_article(&revision, language, extracted, rendered.html, Vec::new()).unwrap();
    if !aliases.is_empty() {
        // As `render_dump_article` does for a page requested by a redirect.
        article.aliases = aliases.to_vec();
        article.revision.content_sha256 = "0".repeat(64);
        article.revision.content_sha256 =
            wiki_source::enterprise_verified::enterprise_normalize::digest_article(&article)
                .unwrap();
    }
    article
}

/// Replays the recorded Hypotenuse replies: the parse response, the image
/// metadata, the SVG originals, and a real PNG for every rendering.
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
        Ok(RED_PNG.to_vec())
    }
}

/// The redirect fixture's title and target, checked against its sidecar.
fn redirect() -> (String, String) {
    let sidecar: Value = serde_json::from_str(include_str!(
        "../../../fixtures/wikimedia/enwiki/qa003/pythagoras-theorem-redirect-777934417.query.json.provenance.json"
    ))
    .unwrap();
    assert_eq!(
        hex(REDIRECT.as_bytes()),
        sidecar["sha256"].as_str().unwrap()
    );
    let reply: Value = serde_json::from_str(REDIRECT).unwrap();
    let page = &reply["query"]["pages"][0];
    let wikitext = page["revisions"][0]["slots"]["main"]["content"]
        .as_str()
        .unwrap();
    let target = wikitext
        .strip_prefix("#Redirect [[")
        .and_then(|rest| rest.split("]]").next())
        .unwrap();
    (
        page["title"].as_str().unwrap().to_owned(),
        target.to_owned(),
    )
}

fn write_pack(
    dir: &Path,
    pack_id: &str,
    project: &str,
    articles: &[Article],
    media: &DumpMediaStore,
) -> std::path::PathBuf {
    let path = dir.join(format!("{pack_id}.wpack"));
    let mut out = std::fs::File::create(&path).unwrap();
    write_dump_pack(
        articles,
        media,
        &DumpPackIdentity {
            pack_id,
            project,
            generation: "2026-11-01",
            inventory_sha256: &"ab".repeat(32),
            definition_sha256: &"cd".repeat(32),
            definition_id: pack_id,
        },
        &dir.join(format!("{pack_id}-tree")),
        &mut out,
    )
    .unwrap();
    path
}

/// The English pack: every enwiki kind, Hypotenuse with its images.
fn english_pack(dir: &Path) -> std::path::PathBuf {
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
            passed_over: Vec::new(),
        },
        &mut media,
        None,
    )
    .unwrap();
    let (alias, target) = redirect();
    let mut articles = vec![
        hypotenuse,
        text_article(
            &fixture!("enwiki/rag003/fourier-transform-1387638169.parse.json.zst"),
            "en",
            &[],
        ),
        text_article(
            &fixture!("enwiki/rag003/recursion-computer-science-1387800187.parse.json.zst"),
            "en",
            &[],
        ),
        text_article(
            &fixture!("enwiki/rag003/electron-1388526137.parse.json.zst"),
            "en",
            &[],
        ),
        text_article(
            &fixture!("enwiki/rag003/euler-s-identity-1388094100.parse.json.zst"),
            "en",
            &[],
        ),
        text_article(
            &fixture!("enwiki/rag003/pythagorean-theorem-1386629982.parse.json.zst"),
            "en",
            &[alias],
        ),
        text_article(
            &fixture!("enwiki/qa003/mercury-1387325808.parse.json.zst"),
            "en",
            &[],
        ),
    ];
    assert_eq!(articles[5].title, target);
    articles.sort_by_key(|article| article.key.page_id);
    write_pack(dir, "qa003-en", "enwiki", &articles, &media)
}

fn one_article_pack(
    dir: &Path,
    pack_id: &str,
    fixture: &Fixture,
    language: &str,
) -> std::path::PathBuf {
    let media = DumpMediaStore::create(&dir.join(format!("{pack_id}-media"))).unwrap();
    let article = text_article(fixture, language, &[]);
    let project = article.key.project.clone();
    write_pack(dir, pack_id, &project, &[article], &media)
}

/// The definition a build of `pack_id` stands for (its identity only: the
/// articles are chosen by the test, not resolved from a dump).
fn definition(pack_id: &str) -> PackDefinition {
    PackDefinition {
        schema: DEFINITION_SCHEMA,
        definition_id: pack_id.replace('-', "_"),
        pack_id: pack_id.into(),
        name: pack_id.into(),
        project: if pack_id.ends_with("-ru") {
            "ruwiki"
        } else if pack_id.ends_with("-ja") {
            "jawiki"
        } else {
            "enwiki"
        }
        .into(),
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

/// Finish the builder's verified pack as every build does (REM-010.2):
/// `build_output::complete`, the step build jobs and the CLI's direct
/// build end with, writes the installable set (article pack and the image
/// volumes it needs, verified, custom). Returns it, image volumes first.
fn library_packs(dir: &Path, built: &Path, subject: &str) -> Vec<PathBuf> {
    let folder = dir.join(format!("{subject}-library"));
    let outputs = complete(&definition(subject), built, &folder).unwrap();
    assert!(outputs
        .iter()
        .all(|output| output.lineage.contains("/custom/")));
    outputs
        .into_iter()
        .map(|output| folder.join(output.file))
        .collect()
}

/// Install `v1`'s library packs; returns the article pack's digest.
fn install(library: &OfflineLibrary, dir: &Path, v1: &Path, subject: &str) -> String {
    let mut digest = None;
    for path in library_packs(dir, v1, subject) {
        let pack = support::install(library, &path).unwrap();
        if pack.kind == wiki_ffi::android::PackKind::Articles {
            digest = Some(pack.digest);
        }
    }
    digest.expect("an article pack")
}

fn open(library: &OfflineLibrary, project: &str, title: &str) -> ArticlePage {
    let hit = library
        .search(title.to_owned(), 10)
        .unwrap()
        .into_iter()
        .find(|hit| hit.title == title)
        .unwrap_or_else(|| panic!("search for {title:?} did not list it"));
    assert_eq!(hit.project, project);
    library
        .open_page(hit.project, hit.page_id)
        .unwrap()
        .unwrap_or_else(|| panic!("{title} did not open"))
}

/// Offline pages never load anything from the network: every source is
/// a pack image under the reader's local image base (served by the app,
/// never fetched), and no script, frame or stylesheet survives sanitising.
fn assert_offline_document(page: &ArticlePage) {
    let html = page.html.to_lowercase();
    for (at, _) in html.match_indices("src=\"") {
        let value = &html[at + 5..];
        assert!(
            value.starts_with(wiki_source::reader_document::READER_IMAGE_BASE),
            "{}: {}",
            page.title,
            &value[..value.len().min(80)]
        );
    }
    for remote in ["srcset=", "<script", "<iframe", "<link", "url("] {
        assert!(!html.contains(remote), "{}: {remote}", page.title);
    }
    assert!(!page.attribution_html.is_empty(), "{}", page.title);
}

#[test]
fn real_articles_of_every_kind_read_offline_and_failures_are_contained() {
    let dir = test_dir("qa003-matrix");
    let library =
        OfflineLibrary::new(dir.0.join("library").to_string_lossy().into_owned()).unwrap();

    // English: every kind of article in one pack.
    let english = install(&library, &dir.0, &english_pack(&dir.0), "qa003-en");

    let short = open(&library, "enwiki", "Hypotenuse");
    assert_offline_document(&short);
    assert!(
        !short.images.is_empty(),
        "the short article keeps its figures"
    );
    for digest in short.images.values() {
        let served = library
            .read_image(digest.clone())
            .unwrap()
            .expect("packed image");
        assert_eq!(&hex(&served.bytes), digest);
    }

    let long = open(&library, "enwiki", "Fourier transform");
    assert_offline_document(&long);
    assert!(
        long.html.len() > 200_000,
        "long article kept whole: {}",
        long.html.len()
    );
    assert!(long.html.contains("<table"), "tables kept");
    assert!(long.html.contains("<math"), "maths kept");

    let tables = open(&library, "enwiki", "Recursion (computer science)");
    assert_offline_document(&tables);
    assert!(tables.html.matches("<table").count() >= 5);

    let science = open(&library, "enwiki", "Electron");
    assert_offline_document(&science);
    let maths = open(&library, "enwiki", "Euler's identity");
    assert_offline_document(&maths);
    assert!(maths.html.contains("<math"));

    // The redirect resolves to its target, by search and by link.
    let (alias, target) = redirect();
    let by_link = library
        .open_reader_title("enwiki".into(), alias.clone(), false)
        .unwrap()
        .expect("redirect resolves");
    assert_eq!(by_link.title, target);
    let hits = library.search(alias, 5).unwrap();
    assert_eq!(hits[0].title, target);

    // The disambiguation page opens; the pages it lists are not in this
    // pack, and offline they are reported missing rather than fetched.
    let mercury = open(&library, "enwiki", "Mercury");
    assert_offline_document(&mercury);
    assert!(mercury.html.contains("Mercury (planet)"));
    assert!(library
        .open_reader_title("enwiki".into(), "Mercury (planet)".into(), false)
        .unwrap()
        .is_none());

    // Non-English Unicode, each in its own pack.
    let _russian = install(
        &library,
        &dir.0,
        &one_article_pack(
            &dir.0,
            "qa003-ru",
            &fixture!("ruwiki/qa003/гипотенуза-156098404.parse.json.zst"),
            "ru",
        ),
        "qa003-ru",
    );
    install(
        &library,
        &dir.0,
        &one_article_pack(
            &dir.0,
            "qa003-ja",
            &fixture!("jawiki/qa003/潮汐-111580865.parse.json.zst"),
            "ja",
        ),
        "qa003-ja",
    );
    let ru = open(&library, "ruwiki", "Гипотенуза");
    assert_offline_document(&ru);
    // Case folding beyond ASCII: lower-case Cyrillic finds the title.
    assert_eq!(
        library.search("гипотенуза".into(), 5).unwrap()[0].title,
        "Гипотенуза"
    );
    assert_eq!(
        library.search("катетов".into(), 5).unwrap()[0].title,
        "Гипотенуза"
    );

    let ja = open(&library, "jawiki", "潮汐");
    assert_offline_document(&ja);
    // A word from the body: Japanese is written without spaces.
    for word in ["引力", "満潮", "月"] {
        let hits = library.search(word.into(), 5).unwrap();
        assert_eq!(
            hits.first().map(|h| h.title.as_str()),
            Some("潮汐"),
            "{word}"
        );
    }

    // ---- Failures ----

    // An interrupted pack install: the stream breaks half way. Nothing is
    // installed and the library still reads.
    let before = library.list_packs().unwrap();
    let english_paths = library_packs(&dir.0, &english_pack_path(&dir.0), "qa003-en-again");
    let article_pack = english_paths.last().unwrap();
    let bytes = std::fs::read(article_pack).unwrap();
    let broken = library.install_pack_stream(
        Arc::new(Breaking {
            bytes: Mutex::new(bytes[..bytes.len() / 2].to_vec()),
        }),
        Arc::new(Approve),
        1 << 30,
    );
    assert!(broken.is_err(), "a broken stream installs nothing");
    assert_eq!(library.list_packs().unwrap(), before);
    open(&library, "enwiki", "Electron");

    // A pack of a newer format is named as such and changes nothing.
    let mut newer = bytes.clone();
    newer[..8].copy_from_slice(b"FWPACK09");
    let newer_path = dir.0.join("newer.wpack");
    std::fs::write(&newer_path, &newer).unwrap();
    assert_eq!(
        support::install(&library, &newer_path).unwrap_err(),
        LibraryError::NeedsNewerApp
    );
    // So is a pack of the retired single-pack format.
    assert_eq!(
        support::install(&library, &english_pack_path(&dir.0)).unwrap_err(),
        LibraryError::FormatNoLongerSupported
    );
    assert_eq!(library.list_packs().unwrap(), before);

    // A damaged installed pack: a byte changed every 512 bytes of its
    // articles. Each damaged article is refused, never shown, and the
    // other installed packs are unaffected.
    let installed = dir
        .0
        .join("library/library/packs")
        .join(format!("{english}.wpack"));
    let header = read_header(&mut std::fs::File::open(&installed).unwrap(), u64::MAX).unwrap();
    let (shard, offset) = header
        .object_offsets()
        .into_iter()
        .find(|(object, _)| object.path == ARTICLE_SHARD)
        .map(|(object, offset)| (object.bytes, offset))
        .unwrap();
    let mut stored = std::fs::read(&installed).unwrap();
    for at in (offset..offset + shard).step_by(512) {
        stored[at as usize] ^= 0x55;
    }
    std::fs::write(&installed, &stored).unwrap();
    // One process holds a library at a time (exclusive lock).
    drop(library);
    let reopened =
        OfflineLibrary::new(dir.0.join("library").to_string_lossy().into_owned()).unwrap();
    for title in [
        "Hypotenuse",
        "Fourier transform",
        "Recursion (computer science)",
        "Electron",
        "Euler's identity",
        "Pythagorean theorem",
        "Mercury",
    ] {
        assert_eq!(
            reopened
                .open_reader_title("enwiki".into(), title.into(), false)
                .unwrap_err(),
            LibraryError::VerificationFailed,
            "{title}"
        );
    }
    // The library itself, and the other installed packs, are unaffected.
    assert_eq!(reopened.list_packs().unwrap().len(), before.len());
    open(&reopened, "ruwiki", "Гипотенуза");
}

fn english_pack_path(dir: &Path) -> std::path::PathBuf {
    dir.join("qa003-en.wpack")
}

/// A pack stream that ends early with an error, as a cut download would.
struct Breaking {
    bytes: Mutex<Vec<u8>>,
}

impl PackSource for Breaking {
    fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError> {
        let mut bytes = self.bytes.lock().unwrap();
        if bytes.is_empty() {
            return Err(LibraryError::Storage {
                detail: "the download was cut".into(),
            });
        }
        let take = bytes.len().min(max_bytes as usize);
        Ok(bytes.drain(..take).collect())
    }
}

struct Approve;

impl InstallReviewer for Approve {
    fn approve(&self, _review: PackReview) -> bool {
        true
    }
}

/// The footnote IDs (`cite_note-…`) an HTML page carries.
fn footnotes(html: &str) -> std::collections::BTreeSet<String> {
    html.split("cite_note-")
        .skip(1)
        .map(|rest| {
            rest.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .collect()
        })
        .collect()
}

/// The rendered HTML a recorded `action=parse` reply carries.
fn parse_text(reply: &str) -> String {
    let reply: Value = serde_json::from_str(reply).unwrap();
    reply["parse"]["text"].as_str().unwrap().to_owned()
}

/// REM-010.3: the same real revisions, read offline, are the exact pinned
/// revisions with every footnote and every image credit. An article pack
/// installed before its image volume still opens and names the volume;
/// the volume arriving later fills it in. A newer copy of an article in a
/// second pack is read while installed, and removing it falls back to the
/// first pack's copy. No transport exists anywhere in this test.
#[test]
fn real_articles_keep_exact_revisions_footnotes_credits_and_volume_dependencies() {
    let dir = test_dir("rem010-3-matrix");
    let library =
        OfflineLibrary::new(dir.0.join("library").to_string_lossy().into_owned()).unwrap();
    let packs = library_packs(&dir.0, &english_pack(&dir.0), "rem010-en");
    let (volumes, articles): (Vec<_>, Vec<_>) = packs.iter().partition(|path| {
        read_header(&mut std::fs::File::open(path).unwrap(), u64::MAX)
            .unwrap()
            .manifest
            .kind
            == PackKind::Images
    });
    assert_eq!((volumes.len(), articles.len()), (1, 1), "{packs:?}");

    // The article pack first: text opens, the figures name their volume.
    support::install(&library, articles[0]).unwrap();
    let waiting = open(&library, "enwiki", "Hypotenuse");
    assert_offline_document(&waiting);
    assert!(!waiting.unavailable_images.is_empty());
    let lineage = waiting.unavailable_images[0]
        .volume
        .as_ref()
        .expect("the volume is named")
        .lineage
        .clone();
    let built_volume = read_header(&mut std::fs::File::open(volumes[0]).unwrap(), u64::MAX)
        .unwrap()
        .manifest
        .lineage;
    assert_eq!(lineage, built_volume, "the figures name the built volume");
    assert!(waiting.unavailable_images.iter().all(|image| image
        .volume
        .as_ref()
        .map(|v| &v.lineage)
        == Some(&lineage)));
    assert!(waiting.html.contains("foundation-image-unavailable"));
    assert!(
        waiting
            .html
            .contains("It is always the longest side of the triangle."),
        "the text is there"
    );

    // Interrupted: the volume's download is cut halfway. Nothing is
    // installed, the article still reads with its notes, and reopening the
    // library (as after the app is killed) finds the same state and no
    // half-installed volume.
    let before = library.list_packs().unwrap();
    let volume_bytes = std::fs::read(volumes[0]).unwrap();
    let cut = library.install_pack_stream(
        Arc::new(Breaking {
            bytes: Mutex::new(volume_bytes[..volume_bytes.len() / 2].to_vec()),
        }),
        Arc::new(Approve),
        1 << 30,
    );
    assert!(cut.is_err(), "a cut volume download installs nothing");
    assert_eq!(library.list_packs().unwrap(), before);
    drop(library);
    let library =
        OfflineLibrary::new(dir.0.join("library").to_string_lossy().into_owned()).unwrap();
    assert_eq!(library.list_packs().unwrap(), before);
    let reopened = open(&library, "enwiki", "Hypotenuse");
    assert_eq!(
        reopened.unavailable_images.len(),
        waiting.unavailable_images.len()
    );
    assert_eq!(reopened.html, waiting.html);

    // The volume arrives in full: every figure is drawn from it.
    support::install(&library, volumes[0]).unwrap();
    let hypotenuse = open(&library, "enwiki", "Hypotenuse");
    assert!(hypotenuse.unavailable_images.is_empty());
    assert!(!hypotenuse.html.contains("foundation-image-unavailable"));
    assert_eq!(hypotenuse.images.len(), 3, "{:?}", hypotenuse.images);

    // Exact revisions, every footnote, every credit.
    assert_eq!(hypotenuse.revision_id, 1383416967);
    let source = footnotes(&parse_text(HYPOTENUSE_PARSE));
    assert!(!source.is_empty());
    assert_eq!(footnotes(&hypotenuse.html), source, "Hypotenuse footnotes");
    for credit in [
        "CC BY-SA 3.0",
        "Dmcq",
        "Wapcaplet",
        "Hypotenuse.svg",
        "Pythagorean.svg",
    ] {
        assert!(
            hypotenuse.attribution_html.contains(credit),
            "the credits do not show {credit}: {}",
            hypotenuse.attribution_html
        );
    }
    for (title, fixture) in [
        (
            "Fourier transform",
            fixture!("enwiki/rag003/fourier-transform-1387638169.parse.json.zst"),
        ),
        (
            "Electron",
            fixture!("enwiki/rag003/electron-1388526137.parse.json.zst"),
        ),
        (
            "Euler's identity",
            fixture!("enwiki/rag003/euler-s-identity-1388094100.parse.json.zst"),
        ),
        (
            "Mercury",
            fixture!("enwiki/qa003/mercury-1387325808.parse.json.zst"),
        ),
    ] {
        let (revision, body) = pinned(&fixture);
        let page = open(&library, "enwiki", title);
        assert_eq!(page.revision_id, revision.revision_id, "{title} revision");
        let expected = footnotes(&parse_text(&body));
        assert!(
            title == "Mercury" || !expected.is_empty(),
            "{title} has no footnotes to compare"
        );
        assert_eq!(footnotes(&page.html), expected, "{title} footnotes");
        assert!(
            page.attribution_html.contains("CC BY-SA 4.0")
                && page
                    .attribution_html
                    .contains(&revision.revision_id.to_string()),
            "{title} credits: {}",
            page.attribution_html
        );
    }

    // Overlap: a second pack holds a newer copy of Electron. The revision
    // ID is patched (synthetic newer revision of the real text).
    let electron = fixture!("enwiki/rag003/electron-1388526137.parse.json.zst");
    let mut newer = text_article(&electron, "en", &[]);
    newer.revision.revision_id += 1;
    newer.revision.content_sha256 = "0".repeat(64);
    newer.revision.content_sha256 =
        wiki_source::enterprise_verified::enterprise_normalize::digest_article(&newer).unwrap();
    let media = DumpMediaStore::create(&dir.0.join("overlap-media")).unwrap();
    let overlap = write_pack(&dir.0, "rem010-overlap", "enwiki", &[newer], &media);
    let overlap = install(&library, &dir.0, &overlap, "rem010-overlap");
    assert_eq!(
        open(&library, "enwiki", "Electron").revision_id,
        1388526137 + 1,
        "the newer copy is read"
    );
    library.remove_pack(overlap).unwrap();
    assert_eq!(
        open(&library, "enwiki", "Electron").revision_id,
        1388526137,
        "removing the newer copy falls back to the first pack's"
    );
    assert_eq!(
        library.search("Electron".into(), 10).unwrap()[0].title,
        "Electron"
    );
}
