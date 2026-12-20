//! Shared host-test helpers: temporary directories and small article packs.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use wiki_ffi::android::{
    InstallReviewer, LibraryError, LibraryPack, OfflineLibrary, PackReview, PackSource,
};
use wiki_model::{
    Article, ArticleKey, Block, BlockContent, MediaAsset, Revision, ARTICLE_SCHEMA_VERSION,
};
use wiki_pack_builder::v2_pack::{article_pack, image_volume, BuiltPack, PackLabel};
use wiki_pack_format::manifest::{Origin, SourceKind, SourceSnapshot};
use wiki_pack_format::v2::container::read_header;
use wiki_pack_format::v2::manifest::Object;

pub struct TestDir(pub PathBuf);

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn test_dir(label: &str) -> TestDir {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "wiki-ffi-android-{label}-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    TestDir(dir)
}

pub fn article(page_id: u64, title: &str, text: &str) -> Article {
    Article {
        schema_version: ARTICLE_SCHEMA_VERSION,
        key: ArticleKey {
            project: "enwiki".into(),
            page_id,
        },
        revision: Revision {
            revision_id: 7000 + page_id,
            timestamp: "2026-11-01T00:00:00Z".into(),
            content_sha256: "a".repeat(64),
        },
        title: title.into(),
        display_title: title.into(),
        language: "en".into(),
        namespace: 0,
        aliases: vec![],
        wikidata_id: None,
        lead: vec![Block {
            ordinal: 0,
            content: BlockContent::Paragraph(text.into()),
        }],
        sections: vec![],
        references: vec![],
        links: vec![],
        media: vec![],
        rendered_html: format!("<article><h1>{title}</h1><p>{text}</p></article>"),
        is_disambiguation: false,
        omitted_media: Vec::new(),
    }
}

/// Build a two-article pack file and return its path.
pub fn build_pack(dir: &Path, pack_id: &str) -> PathBuf {
    build_pack_at(dir, pack_id, 7000)
}

/// Like `build_pack`, with each article's revision ID `base + page_id`
/// (a newer snapshot of the same pages).
pub fn build_pack_at(dir: &Path, pack_id: &str, revision_base: u64) -> PathBuf {
    build_pack_of(dir, pack_id, sample_articles(revision_base))
}

/// Like `build_pack_at`, as `version` of its lineage (REM-004.5).
pub fn build_pack_version_at(
    dir: &Path,
    pack_id: &str,
    version: u64,
    revision_base: u64,
) -> PathBuf {
    build_pack_version(dir, pack_id, version, sample_articles(revision_base))
}

/// The sample's Moon and Tide, each at revision `revision_base + page_id`.
fn sample_articles(revision_base: u64) -> Vec<Article> {
    [
        {
            // A long page for reader scroll restoration (MOB-004); its text
            // block, used by search and chat, is unchanged.
            let mut moon = article(1, "Moon", "The Moon orbits the Earth.");
            let mut filler = String::new();
            for n in 1..=40 {
                filler.push_str(&format!(
                    "<p>Synthetic paragraph {n} about the Moon, for scrolling.</p>"
                ));
            }
            moon.rendered_html = format!(
                "<article><h1>Moon</h1><p>The Moon orbits the Earth.</p>{filler}</article>"
            );
            moon
        },
        {
            // An in-pack article link and an external link for the reader
            // (MOB-002); the text blocks used by search and chat are unchanged.
            let mut tide = article(2, "Tide", "Tides follow the Moon's gravity.");
            tide.rendered_html = concat!(
                "<article><p>Tides follow the <a href=\"./Moon\">Moon</a>'s gravity.</p>",
                "<p><a href=\"https://en.wikipedia.org/wiki/Tide\">Tide on Wikipedia</a></p>",
                "</article>"
            )
            .into();
            tide
        },
    ]
    .into_iter()
    .map(|mut article| {
        article.revision.revision_id = revision_base + article.key.page_id;
        article
    })
    .collect()
}

/// The label of a custom test pack: lineage `enwiki/<pack_id>`.
pub fn label(pack_id: &str, version: u64) -> PackLabel {
    PackLabel {
        pack_id: pack_id.into(),
        project: "enwiki".into(),
        snapshot: "20261101".into(),
        origin: Origin::Custom {
            definition_id: "moon".into(),
        },
        lineage: format!("enwiki/{pack_id}"),
        version,
        source: SourceSnapshot {
            kind: SourceKind::PublicDump,
            snapshot_id: "enwiki-20261101".into(),
            manifest_sha256: "0".repeat(64),
        },
        definition_sha256: "0".repeat(64),
        text_spdx: "CC-BY-SA-4.0".into(),
    }
}

/// A custom article pack of exactly `articles` (revision IDs as given).
pub fn build_pack_of(dir: &Path, pack_id: &str, articles: Vec<Article>) -> PathBuf {
    build_pack_version(dir, pack_id, 1, articles)
}

/// [`build_pack_of`] as `version` of its lineage.
pub fn build_pack_version(
    dir: &Path,
    pack_id: &str,
    version: u64,
    articles: Vec<Article>,
) -> PathBuf {
    let articles = articles.into_iter().map(|a| (a, vec![])).collect();
    let built = article_pack(&label(pack_id, version), articles, vec![]).unwrap();
    let path = dir.join(format!("{pack_id}-v{version}.wpack"));
    fs::write(&path, built.bytes(None).unwrap()).unwrap();
    path
}

/// Reads a pack file for [`OfflineLibrary::install_pack_stream`].
pub struct FileSource(pub std::sync::Mutex<fs::File>);

impl PackSource for FileSource {
    fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError> {
        use std::io::Read;
        let mut buffer = vec![0; max_bytes as usize];
        let count = self
            .0
            .lock()
            .unwrap()
            .read(&mut buffer)
            .map_err(|_| LibraryError::SourceFailed)?;
        buffer.truncate(count);
        Ok(buffer)
    }
}

/// Approves (or declines) every pack and records what it was shown.
#[derive(Default)]
pub struct Reviewer {
    pub decline: bool,
    pub seen: std::sync::Mutex<Vec<PackReview>>,
}

impl InstallReviewer for Reviewer {
    fn approve(&self, review: PackReview) -> bool {
        self.seen.lock().unwrap().push(review);
        !self.decline
    }
}

pub fn source(path: &Path) -> std::sync::Arc<FileSource> {
    std::sync::Arc::new(FileSource(std::sync::Mutex::new(
        fs::File::open(path).unwrap(),
    )))
}

/// Install the pack file at `path`, approved, streamed as the app does.
pub fn install(library: &OfflineLibrary, path: &Path) -> Result<LibraryPack, LibraryError> {
    library.install_pack_stream(
        source(path),
        std::sync::Arc::new(Reviewer::default()),
        fs::metadata(path).unwrap().len(),
    )
}

pub fn library(dir: &Path) -> std::sync::Arc<OfflineLibrary> {
    OfflineLibrary::new(dir.join("library").to_string_lossy().into_owned()).unwrap()
}

/// A valid 32×32 solid red PNG (212, 0, 0): easy to find in a screenshot.
pub const RED_PNG: [u8; 97] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x20, 0x08, 0x02, 0x00, 0x00, 0x00, 0xfc, 0x18, 0xed,
    0xa3, 0x00, 0x00, 0x00, 0x28, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0xed, 0xcd, 0x41, 0x09, 0x00,
    0x00, 0x08, 0x00, 0xb1, 0xeb, 0x9f, 0xcf, 0x40, 0xa6, 0xf0, 0x21, 0x0c, 0xf6, 0x5f, 0x53, 0xa7,
    0x12, 0x08, 0x04, 0x02, 0x81, 0x40, 0x20, 0x10, 0x08, 0x04, 0x5f, 0x82, 0x05, 0x89, 0x97, 0x50,
    0x2e, 0xe5, 0xe7, 0xaa, 0xd0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60,
    0x82,
];

pub fn red_png_sha256() -> String {
    format!("{:x}", Sha256::digest(RED_PNG))
}

/// A 32×32 solid blue square, in the SVG sanitiser's exact form.
pub fn blue_svg() -> Vec<u8> {
    wiki_store::pack_svg::sanitize_svg(
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"32\" height=\"32\" \
          viewBox=\"0 0 32 32\"><rect width=\"32\" height=\"32\" fill=\"#0000d4\"/></svg>",
    )
    .unwrap()
}

/// The image volume [`build_image_pack`] writes beside its article pack.
pub fn image_volume_path(dir: &Path, pack_id: &str) -> PathBuf {
    dir.join(format!("{pack_id}-images.wpack"))
}

/// A one-article pack ("Right triangle", page 3) with two figures (PACK-003):
/// [`RED_PNG`] and [`blue_svg`], a vector, held in an image volume written
/// to [`image_volume_path`]. Deterministic.
pub fn build_image_pack(dir: &Path, pack_id: &str) -> PathBuf {
    build_image_pack_with_svg(dir, pack_id, &blue_svg())
}

/// Install [`build_image_pack`]'s article pack and image volume.
pub fn install_image_pack(library: &OfflineLibrary, dir: &Path, pack_id: &str) -> LibraryPack {
    let pack = build_image_pack(dir, pack_id);
    install(library, &image_volume_path(dir, pack_id)).unwrap();
    install(library, &pack).unwrap()
}

/// [`build_image_pack`] with `svg` as the stored bytes of the SVG figure.
pub fn build_image_pack_with_svg(dir: &Path, pack_id: &str, svg: &[u8]) -> PathBuf {
    let digest = red_png_sha256();
    let svg_digest = format!("{:x}", Sha256::digest(svg));
    let mut page = article(3, "Right triangle", "A triangle with one right angle.");
    page.revision.revision_id = 7003;
    page.media = vec![
        MediaAsset {
            source_url: "https://upload.wikimedia.org/wikipedia/commons/8/8a/Red_square.png".into(),
            mime_type: "image/png".into(),
            sha256: Some(digest),
            license: "CC0".into(),
            creator: "Synthetic test image".into(),
            attribution: "Synthetic test image, CC0".into(),
            is_av_preview: false,
            derivation: None,
        },
        MediaAsset {
            source_url: "https://upload.wikimedia.org/wikipedia/commons/b/b1/Blue_square.svg"
                .into(),
            mime_type: "image/svg+xml".into(),
            sha256: Some(svg_digest),
            license: "CC0".into(),
            creator: "Synthetic test image".into(),
            attribution: "Synthetic test image, CC0".into(),
            is_av_preview: false,
            derivation: Some(wiki_model::MediaDerivation::SanitizedSvg),
        },
    ];
    page.rendered_html = concat!(
        "<article><p>A triangle with one right angle.</p>",
        "<figure><a href=\"./File:Red_square.png\" class=\"mw-file-description\">",
        "<img src=\"//upload.wikimedia.org/wikipedia/commons/thumb/8/8a/Red_square.png/220px-Red_square.png\" ",
        "alt=\"A red square\" width=\"220\" height=\"220\"></a>",
        "<figcaption>A red square</figcaption></figure>",
        "<figure><a href=\"./File:Blue_square.svg\" class=\"mw-file-description\">",
        "<img src=\"//upload.wikimedia.org/wikipedia/commons/thumb/b/b1/Blue_square.svg/220px-Blue_square.svg.png\" ",
        "alt=\"A blue square\" width=\"220\" height=\"220\"></a>",
        "<figcaption>A blue square (vector)</figcaption></figure></article>"
    )
    .into();
    let volume_lineage = format!("enwiki/images/{pack_id}");
    let built = article_pack(
        &label(pack_id, 1),
        vec![(page, vec![])],
        vec![volume_lineage.clone()],
    )
    .unwrap();
    let path = dir.join(format!("{pack_id}.wpack"));
    fs::write(&path, built.bytes(None).unwrap()).unwrap();
    let mut volume_label = label(&format!("{pack_id}-images"), 1);
    volume_label.lineage = volume_lineage;
    let volume = image_volume(
        &volume_label,
        vec![
            ("image/png".into(), RED_PNG.to_vec()),
            ("image/svg+xml".into(), svg.to_vec()),
        ],
    )
    .unwrap();
    fs::write(image_volume_path(dir, pack_id), volume.bytes(None).unwrap()).unwrap();
    path
}

/// `volume` holding exactly `images` as declared, with an index listing
/// them, bypassing the builder's checks of the images themselves.
pub fn with_images(volume: BuiltPack, images: Vec<(&str, Vec<u8>)>) -> BuiltPack {
    let mut entries: Vec<(String, &str, Vec<u8>)> = images
        .into_iter()
        .map(|(mime, bytes)| (format!("{:x}", Sha256::digest(&bytes)), mime, bytes))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let listed: Vec<String> = entries
        .iter()
        .map(|(digest, mime, bytes)| {
            format!(
                "{{\"sha256\":\"{digest}\",\"mime\":\"{mime}\",\"bytes\":{}}}",
                bytes.len()
            )
        })
        .collect();
    let index = format!("{{\"version\":1,\"images\":[{}]}}\n", listed.join(","));
    let mut contents = vec![("image-index.json".to_owned(), index.into_bytes())];
    for (digest, _, bytes) in entries {
        contents.push((format!("images/{digest}"), bytes));
    }
    contents.sort_by(|a, b| a.0.cmp(&b.0));
    let mut manifest = volume.manifest;
    manifest.counts.images = contents.len() as u64 - 1;
    manifest.objects = contents
        .iter()
        .map(|(path, bytes)| Object {
            path: path.clone(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
            bytes: bytes.len() as u64,
        })
        .collect();
    BuiltPack { manifest, contents }
}

/// The installed file of the pack with `digest` in [`library`]'s library.
pub fn installed_file(dir: &Path, digest: &str) -> PathBuf {
    let library = dir.join("library").join("library");
    let pack = library.join("packs").join(format!("{digest}.wpack"));
    if pack.exists() {
        pack
    } else {
        library.join("images").join(format!("{digest}.wpack"))
    }
}

/// Flip the byte `from_end` bytes before the end of object `object` in the
/// pack file at `path`.
pub fn damage_object(path: &Path, object: &str, from_end: u64) {
    let header = read_header(&mut fs::File::open(path).unwrap(), u64::MAX).unwrap();
    let (bytes, offset) = header
        .object_offsets()
        .into_iter()
        .find(|(o, _)| o.path == object)
        .map(|(o, offset)| (o.bytes, offset))
        .unwrap_or_else(|| panic!("no object {object}"));
    let mut file = fs::read(path).unwrap();
    file[(offset + bytes - 1 - from_end) as usize] ^= 1;
    fs::write(path, file).unwrap();
}
