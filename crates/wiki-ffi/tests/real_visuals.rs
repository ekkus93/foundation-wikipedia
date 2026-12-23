//! REM-014.3: real science and maths visuals and their credits, from build
//! to the reader. Four pinned enwiki revisions (photos; an animated GIF too
//! large to keep animated; an interactive map; a maths article with many
//! references), with the images Wikimedia served for them, are built with
//! the pack builder, finished as every build is (`build_output::complete`,
//! which converts to pack format v2), installed, read, saved from the pack,
//! and moved from an earlier version's saved layout, with no network.
//!
//! Each recorded reply or file is served only for the exact URL its
//! provenance sidecar names.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use serde_json::{json, Value};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use support::{test_dir, RED_PNG};
use wiki_ffi::android::{ArticlePage, OfflineLibrary, PackKind};
use wiki_model::{ArticleKey, MediaDerivation};
use wiki_pack_builder::build_output::complete;
use wiki_pack_builder::map_render::NaturalEarth;
use wiki_pack_builder::pack_build::{
    build_pack, DumpSource, MapSources, PackDefinition, DEFINITION_SCHEMA,
};
use wiki_source::attribution::derivation_note;
use wiki_source::media_download::MediaFileTransport;
use wiki_source::online_fetch::MediaWikiTransport;

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Every recorded reply and file, by the URL it was recorded from, checked
/// against its sidecar's digest.
fn recorded() -> BTreeMap<String, Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/wikimedia");
    let mut found = BTreeMap::new();
    for dir in ["enwiki/rem014", "commonswiki/rem014"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let sidecar = entry.unwrap().path();
            let Some(name) = sidecar.to_str().unwrap().strip_suffix(".provenance.json") else {
                continue;
            };
            let about: Value = serde_json::from_slice(&std::fs::read(&sidecar).unwrap()).unwrap();
            let bytes = std::fs::read(name).unwrap();
            assert_eq!(about["sha256"], sha256(&bytes), "{name}");
            let url = about["source_url"].as_str().unwrap().to_owned();
            assert!(found.insert(url, bytes).is_none(), "{name}: recorded twice");
        }
    }
    found
}

struct Replay(BTreeMap<String, Vec<u8>>);

impl Replay {
    fn reply(&self, url: &str) -> Result<Vec<u8>, String> {
        self.0
            .get(url)
            .cloned()
            .ok_or_else(|| format!("nothing recorded for {url}"))
    }
}

impl MediaWikiTransport for Replay {
    type Error = String;
    fn get(&mut self, url: &str, _max: usize) -> Result<Vec<u8>, String> {
        self.reply(url)
    }
}

impl MediaFileTransport for Replay {
    type Error = String;
    fn get_media(&mut self, url: &str, _accept: &str, _max: usize) -> Result<Vec<u8>, String> {
        self.reply(url)
    }
}

struct Sample {
    slug: &'static str,
    title: &'static str,
    page_id: u64,
    revision_id: u64,
    timestamp: &'static str,
}

const PHOTOS: Sample = Sample {
    slug: "desert-rose",
    title: "Desert rose (crystal)",
    page_id: 747152,
    revision_id: 1379256100,
    timestamp: "2026-10-08T22:19:09Z",
};
const ANIMATION: Sample = Sample {
    slug: "pin-pallet",
    title: "Pin-pallet escapement",
    page_id: 1770454,
    revision_id: 1377489714,
    timestamp: "2026-09-29T17:29:32Z",
};
const MAP: Sample = Sample {
    slug: "anjony",
    title: "Château d'Anjony",
    page_id: 16289551,
    revision_id: 1368694498,
    timestamp: "2026-08-10T15:26:15Z",
};
const MATHS: Sample = Sample {
    slug: "kepler",
    title: "Kepler triangle",
    page_id: 13938136,
    revision_id: 1381517266,
    timestamp: "2026-10-23T01:38:56Z",
};

/// A base map with one square of land around the recorded map's castle. The
/// real Natural Earth data is too large to commit; drawing over it is the
/// same code.
fn base_map() -> NaturalEarth {
    let empty = json!({"type": "FeatureCollection", "features": []});
    let land = json!({"type": "FeatureCollection", "features": [{
        "type": "Feature", "properties": {}, "geometry": {
            "type": "Polygon",
            "coordinates": [[[1.0, 44.0], [4.0, 44.0], [4.0, 46.0], [1.0, 46.0], [1.0, 44.0]]]
        }
    }]});
    let mut layers = vec![empty; 12];
    layers[0] = land.clone();
    layers[6] = land;
    NaturalEarth::from_unpinned_layers(&layers).unwrap()
}

/// Build `sample` from the recorded replies and finish it as every build
/// is finished. Returns the installable packs, image volumes first.
fn build(dir: &Path, sample: &Sample, mut replay: Replay) -> Vec<PathBuf> {
    let xml = format!(
        "<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo><page><title>{}</title>\
         <ns>0</ns><id>{}</id><revision><id>{}</id><timestamp>{}</timestamp><text>x</text>\
         </revision></page></mediawiki>",
        sample.title, sample.page_id, sample.revision_id, sample.timestamp
    );
    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
    encoder.write_all(xml.as_bytes()).unwrap();
    let dump = encoder.finish().unwrap();
    let member = "enwiki-2026-11-01-p1p2.xml.bz2";
    std::fs::write(dir.join(member), &dump).unwrap();
    let definition = PackDefinition {
        schema: DEFINITION_SCHEMA,
        definition_id: sample.slug.replace('-', "_"),
        pack_id: sample.slug.into(),
        name: sample.slug.into(),
        project: "enwiki".into(),
        language: "en".into(),
        source: DumpSource {
            generation: "2026-11-01".into(),
            inventory_sha256: "ab".repeat(32),
            member: member.into(),
            member_sha256: sha256(&dump),
        },
        include: vec![sample.title.into()],
        exclude: Vec::new(),
        categories: None,
        // Small renderings keep the fixtures small.
        image_width: Some(330),
    };
    let base = base_map();
    let built = dir.join("built.wpack");
    let report = build_pack(
        &definition,
        &dir.join(member),
        &dir.join("tree"),
        &built,
        &mut replay,
        &MapSources {
            base: Some(&base),
            extracts: Vec::new(),
        },
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(report.articles, 1);
    assert!(report.notices.is_empty(), "{:?}", report.notices);
    let folder = dir.join("set");
    complete(&definition, &built, &folder)
        .unwrap()
        .into_iter()
        .map(|output| folder.join(output.file))
        .collect()
}

fn open_library(dir: &Path) -> Arc<OfflineLibrary> {
    OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap()
}

/// Install `packs`; returns every digest and the article pack's.
fn install(library: &OfflineLibrary, packs: &[PathBuf]) -> (Vec<String>, String) {
    let mut all = Vec::new();
    let mut articles = None;
    for path in packs {
        let pack = support::install(library, path).unwrap();
        if pack.kind == PackKind::Articles {
            articles = Some(pack.digest.clone());
        }
        all.push(pack.digest);
    }
    (all, articles.unwrap())
}

fn page(library: &OfflineLibrary, sample: &Sample) -> ArticlePage {
    library
        .open_page("enwiki".into(), sample.page_id)
        .unwrap()
        .expect("the article opens")
}

/// Every image the page shows, by digest, checked against it.
fn images(library: &OfflineLibrary, page: &ArticlePage) -> BTreeMap<String, Vec<u8>> {
    page.images
        .values()
        .map(|digest| {
            let image = library
                .read_image(digest.clone())
                .unwrap()
                .unwrap_or_else(|| panic!("{digest} is not stored"));
            assert_eq!(&sha256(&image.bytes), digest);
            (digest.clone(), image.bytes)
        })
        .collect()
}

/// What the reader must show the same however the article is stored.
fn assert_same(found: &ArticlePage, expected: &ArticlePage, how: &str) {
    assert_eq!(found.revision_id, expected.revision_id, "{how}");
    assert_eq!(found.html, expected.html, "{how}: the article changed");
    assert_eq!(
        found.attribution_html, expected.attribution_html,
        "{how}: the credits changed"
    );
    assert_eq!(found.images, expected.images, "{how}");
    assert_eq!(found.still_images, expected.still_images, "{how}");
    assert!(found.unavailable_images.is_empty(), "{how}");
}

/// One credit as the reader's article shows it.
fn assert_credited(attribution: &str, (file, creator, license, derivation): Credit) {
    let item = attribution
        .split("<li>")
        .map(|item| item.split("</li>").next().unwrap())
        .find(|item| item.starts_with(&format!("<strong>{}</strong>", escaped(file))))
        .unwrap_or_else(|| panic!("{file} is not credited: {attribution}"));
    assert!(item.contains(&escaped(creator)), "{file}: {item}");
    assert!(item.contains(&escaped(license)), "{file}: {item}");
    assert!(item.contains(">Source</a>"), "{file}: {item}");
    match derivation {
        Some(derivation) => assert!(item.contains(derivation_note(derivation)), "{file}: {item}"),
        None => assert!(
            !item.contains("foundation-attribution-note"),
            "{file}: {item}"
        ),
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// The article as the converted packs hold it, stored as an earlier version
/// stored a save (its own folder, images in the shared folder).
fn old_layout_save(dir: &Path, packs: &[PathBuf], sample: &Sample) {
    for folder in ["source", "old"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
    }
    let library = wiki_store::library::Library::open(&dir.join("source"), &[]).unwrap();
    for path in packs {
        library
            .install(std::fs::File::open(path).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }
    let article = library.article("enwiki", sample.page_id).unwrap().unwrap();
    let files = dir.join("old-images");
    std::fs::create_dir(&files).unwrap();
    for asset in &article.media {
        let digest = asset.sha256.as_deref().unwrap();
        let (_, bytes) = library.image(digest).unwrap().unwrap();
        std::fs::write(files.join(digest), bytes).unwrap();
    }
    wiki_store::saved_articles::save_article(&dir.join("old"), &article, &files, 1_700_000_000)
        .unwrap();
}

/// A credit expected for one image: file name, creator, licence and what
/// the pack did to it. A drawn map's file is `Map`.
type Credit<'a> = (&'a str, &'a str, &'a str, Option<MediaDerivation>);

/// Build, install, read, save from the pack, remove the packs, and move an
/// earlier version's save in: the article, its images and every credit stay
/// the same. Returns the page as installed, its images, and the credits
/// listed for the pack.
fn follow(
    sample: &Sample,
    replay: Replay,
    credits: &[Credit],
) -> (ArticlePage, BTreeMap<String, Vec<u8>>) {
    let dir = test_dir(sample.slug);
    let dir = &dir.0;
    let packs = build(dir, sample, replay);
    let library = open_library(&dir.join("library"));
    let (digests, article_pack) = install(&library, &packs);

    let installed = page(&library, sample);
    assert_eq!(installed.revision_id, sample.revision_id);
    assert!(installed.unavailable_images.is_empty());
    assert!(
        installed.omitted_images.is_empty(),
        "{:?}",
        installed.omitted_images
    );
    let bytes = images(&library, &installed);
    assert_eq!(bytes.len(), credits.len());
    for digest in bytes.keys() {
        assert!(
            installed.html.contains(&format!("/media/{digest}\"")),
            "{:?}: stored but not shown",
            installed
                .images
                .iter()
                .find(|(_, stored)| *stored == digest)
        );
    }
    assert_eq!(
        count(&installed.html, " src="),
        credits.len(),
        "only the article's images have a source: {}",
        installed.html
    );
    for credit in credits {
        assert_credited(&installed.attribution_html, *credit);
    }
    // The pack's own credits list (SEC-002), as both apps show it.
    let notices = library.pack_notices(article_pack, 0, 100).unwrap();
    assert_eq!(notices.total_credits, credits.len() as u64);
    for (file, creator, license, derivation) in credits {
        let notice = notices
            .credits
            .iter()
            .find(|notice| notice.file == *file)
            .unwrap_or_else(|| panic!("{file} is not listed: {:?}", notices.credits));
        assert_eq!(notice.creator, *creator, "{file}");
        assert_eq!(notice.license, *license, "{file}");
        assert!(notice.source_link.starts_with("https://"), "{file}");
        assert_eq!(
            notice.note,
            derivation.map_or("", derivation_note),
            "{file}"
        );
    }

    let saved = library
        .save_pack_article_offline("enwiki".into(), sample.page_id)
        .unwrap()
        .unwrap();
    assert_eq!(saved.missing_images, 0);
    assert_eq!(saved.saved.images, credits.len() as u64);
    // The article pack first: it needs the image volumes.
    for digest in digests.into_iter().rev() {
        library.remove_pack(digest).unwrap();
    }
    drop(library);
    let library = open_library(&dir.join("library"));
    assert_same(&page(&library, sample), &installed, "saved from the pack");
    assert_eq!(images(&library, &installed), bytes, "saved from the pack");

    old_layout_save(dir, &packs, sample);
    let library = open_library(&dir.join("old"));
    assert!(!dir
        .join("old/saved")
        .join(format!("enwiki.{}", sample.page_id))
        .exists());
    let key = ArticleKey {
        project: "enwiki".into(),
        page_id: sample.page_id,
    };
    let moved = page(&library, sample);
    assert_eq!(moved.project, key.project);
    assert_same(&moved, &installed, "moved from the old layout");
    assert_eq!(images(&library, &moved), bytes, "moved from the old layout");
    (installed, bytes)
}

fn count(html: &str, what: &str) -> usize {
    html.matches(what).count()
}

/// The footnotes the text links to.
fn footnotes(html: &str) -> BTreeSet<String> {
    html.split("href=\"#cite_note-")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().to_owned())
        .collect()
}

/// The recorded rendering of `sample`.
fn rendering(replay: &Replay, sample: &Sample) -> String {
    let url = format!("&oldid={}&", sample.revision_id);
    let body = replay
        .0
        .iter()
        .find(|(key, _)| key.contains(&url))
        .unwrap()
        .1;
    let reply: Value = serde_json::from_slice(body).unwrap();
    reply["parse"]["text"].as_str().unwrap().to_owned()
}

/// Formulas, captions and footnotes of the recorded rendering are all in
/// the page the reader shows.
fn assert_text_kept(page: &ArticlePage, rendering: &str) {
    for tag in ["<math", "<figcaption"] {
        assert_eq!(count(&page.html, tag), count(rendering, tag), "{tag}");
    }
    let linked = footnotes(rendering);
    assert_eq!(footnotes(&page.html), linked);
    for note in &linked {
        assert!(
            page.html.contains(&format!("id=\"cite_note-{note}\""))
                || page.html.contains(&format!("id=\"cite&#95;note-{note}\"")),
            "footnote {note} has no entry"
        );
    }
}

use MediaDerivation::{FirstFrameStill, LossyJpeg, RenderedMap, SanitizedSvg};

#[test]
fn photos_keep_their_credits_from_build_to_saved_and_moved_copies() {
    let replay = Replay(recorded());
    let text = rendering(&replay, &PHOTOS);
    let (page, _) = follow(
        &PHOTOS,
        replay,
        &[
            (
                "Roses_des_Sables_Tunisie.jpg",
                "Didier Descouens",
                "CC BY-SA 4.0",
                Some(LossyJpeg),
            ),
            (
                "Baryte-121038.jpg",
                "Robert M. Lavinsky",
                "CC BY-SA 3.0",
                Some(LossyJpeg),
            ),
            (
                "Desert_flower.jpg",
                "Laura Peña",
                "CC BY-SA 3.0",
                Some(LossyJpeg),
            ),
        ],
    );
    assert_text_kept(&page, &text);
}

#[test]
fn a_large_animation_is_a_labelled_credited_still_wherever_it_is_read() {
    let replay = Replay(recorded());
    let text = rendering(&replay, &ANIMATION);
    let (page, bytes) = follow(
        &ANIMATION,
        replay,
        &[
            (
                "Floating_Balance_Escapement_(2).gif",
                "Glosome",
                "CC BY-SA 4.0",
                Some(FirstFrameStill),
            ),
            (
                "BudgetWatchJeweledPinlever950.jpg",
                "No machine-readable author provided. Sevesteen assumed (based on copyright claims).",
                "CC BY 2.5",
                Some(LossyJpeg),
            ),
        ],
    );
    assert_text_kept(&page, &text);
    assert_eq!(page.still_images.len(), 1);
    let still = &bytes[&page.still_images[0]];
    assert_eq!(&still[..4], b"RIFF", "the first frame, as WebP");
    assert!(still.len() < 200_000, "{} bytes", still.len());
    assert!(page
        .html
        .contains(wiki_source::reader_document::STILL_IMAGE_NOTE));
}

#[test]
fn a_drawn_map_stays_with_its_credit_in_saved_and_moved_copies() {
    let replay = Replay(recorded());
    let text = rendering(&replay, &MAP);
    let (page, bytes) = follow(
        &MAP,
        replay,
        &[
            (
                "Tournemire_-_Chateau_d'Anjony_6.jpg",
                "Christophe.Finot",
                "CC BY-SA 2.5",
                Some(LossyJpeg),
            ),
            (
                "Map",
                wiki_pack_builder::map_render::MAP_CREATOR,
                wiki_pack_builder::map_render::MAP_LICENSE,
                Some(RenderedMap),
            ),
        ],
    );
    assert_text_kept(&page, &text);
    let map = bytes
        .values()
        .find(|bytes| bytes.starts_with(b"<svg"))
        .expect("the drawn map");
    assert!(wiki_store::pack_svg::is_clean_svg(map));
    let digest = sha256(map);
    assert!(
        page.html.contains(&format!("/media/{digest}\"")),
        "{}",
        page.html
    );
}

/// The maths article: 27 formulas, figures from SVG and PNG, and its
/// footnotes and reference list.
#[test]
fn a_maths_article_keeps_its_formulas_references_and_diagram_credits() {
    let replay = Replay(recorded());
    let text = rendering(&replay, &MATHS);
    let (page, _) = follow(&MATHS, replay, KEPLER);
    assert_text_kept(&page, &text);
    assert!(count(&page.html, "<math") > 20);
    assert!(footnotes(&page.html).len() > 15);
}

const KEPLER: &[Credit] = &[
    (
        "Kepler_triangle.svg",
        "Vancho at English Wikipedia",
        "Public domain",
        Some(SanitizedSvg),
    ),
    (
        "Mathematical_Pyramid.svg",
        "Dicklyon at English Wikipedia",
        "Public domain",
        Some(SanitizedSvg),
    ),
    (
        "Kepler_and_the_Deathly_Hallows.svg",
        "David Eppstein",
        "CC0",
        Some(SanitizedSvg),
    ),
    (
        "Coxeter_circles.png",
        "Gandalf61 (talk)",
        "CC BY-SA 3.0",
        None,
    ),
];

/// A diagram whose SVG only wraps one PNG is packed as that PNG (a
/// synthetic wrapper in place of one of the maths article's diagrams). Its
/// credit still names the SVG file, its creator and licence, and says where
/// the picture came from, through conversion, the save and the move.
#[test]
fn a_png_taken_out_of_an_svg_keeps_its_credit_everywhere() {
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><image width=\"32\" height=\"32\" \
         href=\"data:image/png;base64,{}\"/></svg>",
        base64::engine::general_purpose::STANDARD.encode(RED_PNG)
    )
    .into_bytes();
    let mut replay = Replay(recorded());
    let url = "https://upload.wikimedia.org/wikipedia/commons/2/2c/Kepler_triangle.svg";
    assert!(replay.0.insert(url.into(), svg.clone()).is_some());
    let (_, metadata) = replay
        .0
        .iter_mut()
        .find(|(key, _)| key.contains("prop=imageinfo") && key.contains("Kepler+triangle"))
        .unwrap();
    let mut reply: Value = serde_json::from_slice(metadata).unwrap();
    for file in reply["query"]["pages"].as_array_mut().unwrap() {
        if file["title"] == "File:Kepler triangle.svg" {
            file["imageinfo"][0]["size"] = svg.len().into();
            file["imageinfo"][0]["sha1"] = format!("{:x}", Sha1::digest(&svg)).into();
        }
    }
    *metadata = serde_json::to_vec(&reply).unwrap();

    let mut credits = KEPLER.to_vec();
    credits[0].3 = Some(MediaDerivation::EmbeddedPng);
    let (page, bytes) = follow(&MATHS, replay, &credits);
    assert!(
        bytes.values().any(|bytes| bytes == &RED_PNG),
        "the PNG, byte for byte"
    );
    assert!(page
        .attribution_html
        .contains("/wiki/File:Kepler_triangle.svg\""));
}
