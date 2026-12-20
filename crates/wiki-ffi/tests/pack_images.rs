//! PACK-003 through the exported library API: an article pack and its
//! image volume install, the page reports each image's digest, and the
//! image reads back verified. An image changed on disk after install is
//! refused.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use support::{
    blue_svg, build_image_pack, damage_object, image_volume_path, install, install_image_pack,
    installed_file, library, red_png_sha256, test_dir, with_images, RED_PNG,
};
use wiki_ffi::android::LibraryError;
use wiki_pack_format::v2::container::{read_header, read_objects};
use wiki_pack_format::v2::manifest::ARTICLE_SHARD;

#[test]
fn a_pack_image_installs_and_reads_back_verified() {
    let dir = test_dir("pack-images");
    let digest = red_png_sha256();
    let library = library(&dir.0);
    install_image_pack(&library, &dir.0, "image-pack");
    let opened = library.open_page("enwiki".into(), 3).unwrap().unwrap();
    assert_eq!(opened.images.get("Red_square.png"), Some(&digest));
    assert!(
        opened.still_images.is_empty(),
        "a PNG is not an animation still"
    );

    let image = library.read_image(digest.clone()).unwrap().unwrap();
    assert_eq!(image.mime, "image/png");
    assert_eq!(image.bytes, RED_PNG);
    // The SVG figure is kept as a vector, in the sanitiser's exact form.
    let svg_digest = opened.images.get("Blue_square.svg").unwrap().clone();
    let svg = library.read_image(svg_digest.clone()).unwrap().unwrap();
    assert_eq!(svg.mime, "image/svg+xml");
    assert_eq!(svg.bytes, blue_svg());
    assert_eq!(library.read_image("ab".repeat(32)).unwrap(), None);
    assert!(
        library.read_image("../manifest.json".into()).is_err()
            || library
                .read_image("../manifest.json".into())
                .unwrap()
                .is_none()
    );

    // The reader document points the image at the app's local URL.
    let reader = library
        .open_reader_page("enwiki".into(), 3, false)
        .unwrap()
        .unwrap();
    assert!(reader.document.contains(&format!(
        "src=\"https://foundation.invalid/media/{digest}\""
    )));
    assert!(reader.document.contains(&format!(
        "src=\"https://foundation.invalid/media/{svg_digest}\""
    )));
    assert!(!reader.document.contains("upload.wikimedia.org"));

    // Bytes changed on disk after install are never served.
    let volume = library
        .list_packs()
        .unwrap()
        .into_iter()
        .find(|p| p.kind == wiki_ffi::android::PackKind::Images)
        .unwrap();
    damage_object(
        &installed_file(&dir.0, &volume.digest),
        &format!("images/{digest}"),
        20,
    );
    assert!(library.read_image(digest).is_err());
    // The other image is untouched.
    assert_eq!(
        library.read_image(svg_digest).unwrap().unwrap().bytes,
        blue_svg()
    );
}

/// A volume cannot carry an SVG that is not exactly what the sanitiser
/// writes, however it is labelled.
#[test]
fn a_volume_with_an_unsanitised_svg_is_refused() {
    let dir = test_dir("pack-images-hostile-svg");
    let library = library(&dir.0);
    build_image_pack(&dir.0, "honest");
    let honest = image_volume_path(&dir.0, "honest");
    let clean = String::from_utf8(blue_svg()).unwrap();
    for svg in [
        clean.replace("/></svg>", "/><script>alert(1)</script></svg>"),
        clean.replace("<rect", "<rect onload=\"alert(1)\""),
        clean.replace("<rect", "<image href=\"https://evil.example/x.png\"/><rect"),
        // Harmless but not in the exact form: still refused.
        clean.replace("<rect", "<!-- x --><rect"),
        "<html><script>alert(1)</script></html>".to_owned(),
    ] {
        let header = read_header(&mut fs::File::open(&honest).unwrap(), u64::MAX).unwrap();
        let volume = wiki_pack_builder::v2_pack::BuiltPack {
            manifest: header.manifest,
            contents: vec![],
        };
        let hostile = with_images(volume, vec![("image/svg+xml", svg.clone().into_bytes())]);
        let path = dir.0.join("hostile.wpack");
        fs::write(&path, hostile.bytes(None).unwrap()).unwrap();
        assert!(
            matches!(
                install(&library, &path),
                Err(LibraryError::MediaInvalid | LibraryError::VerificationFailed)
            ),
            "{svg}"
        );
    }
    assert!(library.list_packs().unwrap().is_empty());
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic/wpack")
        .join(name)
}

/// The Android image test installs these committed packs: the article
/// pack and its image volume. They must stay exactly what
/// `build_image_pack` produces; regenerate after an intentional change
/// with `WPACK_WRITE_FIXTURE=1 cargo test -p wiki-ffi --test pack_images
/// committed_android_image_fixture` and update their provenance hashes.
#[test]
fn committed_android_image_fixture_matches_the_builder() {
    let first = test_dir("image-fixture-a");
    let second = test_dir("image-fixture-b");
    let pack = fs::read(build_image_pack(&first.0, "android-images")).unwrap();
    let volume = fs::read(image_volume_path(&first.0, "android-images")).unwrap();
    assert_eq!(
        pack,
        fs::read(build_image_pack(&second.0, "android-images")).unwrap(),
        "the pack builder must be deterministic"
    );
    assert_eq!(
        volume,
        fs::read(image_volume_path(&second.0, "android-images")).unwrap()
    );
    let (pack_path, volume_path) = (
        fixture("android-images.wpack"),
        fixture("android-images-volume.wpack"),
    );
    if std::env::var_os("WPACK_WRITE_FIXTURE").is_some() {
        fs::write(&pack_path, &pack).unwrap();
        fs::write(&volume_path, &volume).unwrap();
    }
    assert_eq!(fs::read(pack_path).unwrap(), pack);
    assert_eq!(fs::read(volume_path).unwrap(), volume);
}

/// Every article in the article pack at `path`, in shard order.
fn articles_in(path: &Path) -> Vec<wiki_model::Article> {
    let mut file = std::io::BufReader::new(fs::File::open(path).unwrap());
    let header = read_header(&mut file, u64::MAX).unwrap();
    let mut shard = Vec::new();
    read_objects(&mut file, &header, |object, _, reader| {
        if object.path == ARTICLE_SHARD {
            std::io::Read::read_to_end(reader, &mut shard)?;
        }
        Ok(())
    })
    .unwrap();
    let mut articles = Vec::new();
    let mut at = 0;
    while at < shard.len() {
        let length = u64::from_le_bytes(shard[at..at + 8].try_into().unwrap()) as usize;
        if let wiki_model::PageRecord::Article(article) =
            wiki_store::record_codec::decode_record_at(&shard, at)
                .unwrap()
                .record
        {
            articles.push(*article);
        }
        at += 8 + length;
    }
    articles
}

/// Opt-in audit of a real built pack (PACK-003 evidence): set
/// `PACK003_PACK=<volume.wpack>:<articles.wpack>` and run with `--ignored --nocapture`. Every
/// article's every required image must read back verified, and the reader
/// document must load each one locally and nothing else.
/// `PACK003_SHOW_SIZES` lists every image's size, format and source;
/// `PACK003_DUMP_MAPS=<dir>` writes each drawn map there for review.
/// MOBPACK-003: the document must also keep every formula, table,
/// reference mark and reference entry the stored article has.
#[test]
#[ignore = "needs a built pack; see PACK-003 evidence"]
fn audit_a_real_pack_for_complete_local_images() {
    let Some(packs) = std::env::var_os("PACK003_PACK") else {
        panic!("set PACK003_PACK to .wpack files separated by ':', image volumes first");
    };
    let dir = test_dir("pack-audit");
    let library = library(&dir.0);
    let mut articles = Vec::new();
    for path in packs.to_string_lossy().split(':').filter(|p| !p.is_empty()) {
        let pack = install(&library, std::path::Path::new(path)).unwrap();
        if pack.kind == wiki_ffi::android::PackKind::Articles {
            articles.extend(articles_in(std::path::Path::new(path)));
        }
    }
    let (mut figures, mut bytes) = (0, 0);
    for article in &articles {
        let page = library
            .open_reader_page(article.key.project.clone(), article.key.page_id, false)
            .unwrap()
            .unwrap();
        for asset in &article.media {
            let digest = asset.sha256.clone().expect("every image has bytes");
            let image = library.read_image(digest.clone()).unwrap().unwrap();
            assert_eq!(image.mime, asset.mime_type);
            bytes += image.bytes.len();
            if let Some(dir) = std::env::var_os("PACK003_DUMP_MAPS") {
                if asset.derivation == Some(wiki_model::MediaDerivation::RenderedMap) {
                    fs::write(
                        PathBuf::from(dir).join(format!("{digest}.svg")),
                        &image.bytes,
                    )
                    .unwrap();
                }
            }
            if std::env::var_os("PACK003_SHOW_SIZES").is_some() {
                println!(
                    "    {:>9} {} {:?}{} {}",
                    image.bytes.len(),
                    image.mime,
                    asset.derivation,
                    if asset.is_av_preview {
                        " video still"
                    } else {
                        ""
                    },
                    asset.source_url
                );
            }
            assert!(
                page.document.contains(&format!(
                    "src=\"https://foundation.invalid/media/{digest}\""
                )),
                "{}: {} not shown locally",
                article.title,
                asset.source_url
            );
        }
        let sources = page.document.matches(" src=").count();
        let local = page
            .document
            .matches(" src=\"https://foundation.invalid/media/")
            .count();
        assert_eq!(sources, local, "{}: a non-local source", article.title);
        println!(
            "{}: {} required images, {} shown locally, {} <img> total, {} interactive maps noted",
            article.title,
            article.media.len(),
            local,
            page.document.matches("<img").count(),
            page.document
                .matches("class=\"foundation-map-note\"")
                .count()
        );
        assert!(
            !page.document.contains("maps.wikimedia.org"),
            "{}: a map would load",
            article.title
        );
        if std::env::var_os("PACK003_SHOW_UNUSED").is_some() {
            for tag in page.document.split("<img").skip(1) {
                let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
                if !tag.contains(" src=") {
                    println!("    not loaded: <img{}>", &tag[..tag.len().min(160)]);
                }
            }
        }
        // MOBPACK-003: nothing but images may be dropped on the way to the
        // reader: count math, tables and references in the stored HTML and
        // in the document shown.
        let stored = content_counts(&article.rendered_html);
        let shown = content_counts(&page.document);
        println!(
            "    revision {} stored {stored:?}\n    shown  {shown:?}",
            article.revision.revision_id
        );
        assert_eq!(stored, shown, "{}: content lost on display", article.title);
        figures += article.media.len();
    }
    println!(
        "{} articles, {figures} required images, {bytes} image bytes read back verified",
        articles.len()
    );
}

/// Math, tables, reference marks and reference-list entries in `html`.
#[derive(Debug, PartialEq, Eq)]
struct ContentCounts {
    math: usize,
    tables: usize,
    reference_marks: usize,
    reference_entries: usize,
}

fn content_counts(html: &str) -> ContentCounts {
    ContentCounts {
        math: html.matches("<math").count(),
        tables: html.matches("<table").count(),
        reference_marks: html.matches("id=\"cite_ref-").count(),
        reference_entries: html.matches("id=\"cite_note-").count(),
    }
}

/// An image two article packs use is stored once, in its volume, and the
/// volume cannot be removed while either uses it.
#[test]
fn a_shared_volume_is_kept_while_any_pack_uses_it() {
    let dir = test_dir("shared-volume");
    let library = library(&dir.0);
    let first = install_image_pack(&library, &dir.0, "first-pack");
    let mut page = support::article(4, "Red square", "A red square.");
    page.media = vec![wiki_model::MediaAsset {
        source_url: "https://upload.wikimedia.org/wikipedia/commons/8/8a/Red_square.png".into(),
        mime_type: "image/png".into(),
        sha256: Some(red_png_sha256()),
        license: "CC0".into(),
        creator: "Synthetic test image".into(),
        attribution: "Synthetic test image, CC0".into(),
        is_av_preview: false,
        derivation: None,
    }];
    let second = wiki_pack_builder::v2_pack::article_pack(
        &support::label("second-pack", 1),
        vec![(page, vec![])],
        vec!["enwiki/images/first-pack".into()],
    )
    .unwrap();
    let second_path = dir.0.join("second-pack.wpack");
    fs::write(&second_path, second.bytes(None).unwrap()).unwrap();
    let second = install(&library, &second_path).unwrap();
    assert!(second.missing_volumes.is_empty());

    let volume = library
        .list_packs()
        .unwrap()
        .into_iter()
        .find(|p| p.kind == wiki_ffi::android::PackKind::Images)
        .unwrap();
    assert_eq!(library.list_packs().unwrap().len(), 3, "one volume");
    assert_eq!(
        library.remove_pack(volume.digest.clone()),
        Err(LibraryError::ImagesInUse)
    );
    library.remove_pack(first.digest).unwrap();
    assert_eq!(
        library.remove_pack(volume.digest.clone()),
        Err(LibraryError::ImagesInUse)
    );
    assert_eq!(
        library.read_image(red_png_sha256()).unwrap().unwrap().bytes,
        RED_PNG
    );
    library.remove_pack(second.digest).unwrap();
    library.remove_pack(volume.digest).unwrap();
    assert_eq!(library.read_image(red_png_sha256()).unwrap(), None);
    assert!(library.list_packs().unwrap().is_empty());
}

/// SEC-002: the pack's licence and image credits are listed from the
/// installed pack, with no network.
#[test]
fn an_installed_pack_lists_its_licence_and_image_credits() {
    let dir = test_dir("pack-notices");
    let library = library(&dir.0);
    let pack = install_image_pack(&library, &dir.0, "image-pack").digest;

    let notices = library.pack_notices(pack.clone(), 0, 50).unwrap();
    assert_eq!(notices.license_name, "CC BY-SA 4.0");
    assert_eq!(
        notices.license_link,
        "https://creativecommons.org/licenses/by-sa/4.0/"
    );
    assert_eq!(notices.total_credits, 2);
    assert!(!notices.truncated);
    let files: Vec<&str> = notices.credits.iter().map(|c| c.file.as_str()).collect();
    assert_eq!(files, ["Blue_square.svg", "Red_square.png"]);
    let blue = &notices.credits[0];
    assert_eq!(blue.creator, "Synthetic test image");
    assert_eq!(blue.license, "CC0");
    assert_eq!(
        blue.source_link,
        "https://commons.wikimedia.org/wiki/File:Blue_square.svg"
    );
    assert!(blue.note.starts_with("Vector image with scripts"));
    assert_eq!(notices.credits[1].note, "");

    // Paging: one at a time, past the end is empty, never an error.
    let second = library.pack_notices(pack.clone(), 1, 1).unwrap();
    assert_eq!(second.credits.len(), 1);
    assert_eq!(second.credits[0].file, "Red_square.png");
    assert_eq!(second.total_credits, 2);
    let past = library.pack_notices(pack.clone(), 9, 5).unwrap();
    assert!(past.credits.is_empty());

    // Bad identifiers and missing packs are refused before any work.
    assert!(library.pack_notices("../x".into(), 0, 5).is_err());
    assert!(library.pack_notices(pack.clone(), 0, 0).is_err());
    assert!(library.pack_notices("0".repeat(64), 0, 5).is_err());

    // A pack changed on disk after install is refused, not listed.
    damage_object(&installed_file(&dir.0, &pack), ARTICLE_SHARD, 10);
    assert!(library.pack_notices(pack, 0, 5).is_err());
}

#[test]
fn a_text_only_pack_lists_a_licence_and_no_credits() {
    let dir = test_dir("pack-notices-text");
    let library = library(&dir.0);
    let pack = support::build_pack(&dir.0, "text-pack");
    let digest = install(&library, &pack).unwrap().digest;
    let notices = library.pack_notices(digest, 0, 50).unwrap();
    assert_eq!(notices.total_credits, 0);
    assert!(notices.credits.is_empty());
    assert!(!notices.truncated);
    assert!(!notices.license_name.is_empty());
}

/// REM-014 through the exported API: an article pack installed without its
/// image volume reads its text, says its images are incomplete, names the
/// volume and what to do about it, and each figure shows a note instead of a
/// broken image, in both the desktop page and the Android reader document.
/// Once the volume is imported, everything resolves.
#[test]
fn a_pack_without_its_volume_names_the_volume_and_notes_each_figure() {
    use wiki_ffi::android::{RepairAction, RepairKind, VolumeDependency, VolumeStatus};
    let dir = test_dir("unavailable-images");
    let library = library(&dir.0);
    let pack = build_image_pack(&dir.0, "missing-volume");
    let installed = install(&library, &pack).unwrap();
    let lineage = "enwiki/images/missing-volume".to_string();
    assert!(installed.text_installed);
    assert!(!installed.images_complete);
    assert_eq!(
        installed.volumes,
        vec![VolumeDependency {
            lineage: lineage.clone(),
            status: VolumeStatus::NotInstalled,
        }]
    );
    assert_eq!(installed.missing_volumes, vec![lineage.clone()]);
    // A custom pack: no catalog download, but a file can always be imported.
    assert_eq!(
        installed.repair_actions,
        vec![RepairAction {
            kind: RepairKind::ImportVolumeFile,
            lineage: lineage.clone(),
        }]
    );

    let page = library.open_page("enwiki".into(), 3).unwrap().unwrap();
    let files: Vec<&str> = page
        .unavailable_images
        .iter()
        .map(|image| image.file.as_str())
        .collect();
    assert_eq!(files, vec!["Blue_square.svg", "Red_square.png"]);
    for image in &page.unavailable_images {
        assert_eq!(
            image.volume,
            Some(VolumeDependency {
                lineage: lineage.clone(),
                status: VolumeStatus::NotInstalled,
            })
        );
        assert!(!page.html.contains(&image.sha256), "{}", page.html);
    }
    let note = format!("Image not installed: it is in image volume {lineage}.");
    assert_eq!(page.html.matches(&note).count(), 2, "{}", page.html);
    // No empty frame and no link to nothing: the note stands alone.
    assert!(!page.html.contains("alt=\"A red square\""), "{}", page.html);
    assert!(!page.html.contains("File:Red_square"), "{}", page.html);
    assert!(page.omitted_images.is_empty());
    let reader = library
        .open_reader_page("enwiki".into(), 3, false)
        .unwrap()
        .unwrap();
    assert_eq!(reader.unavailable_images, page.unavailable_images);
    assert_eq!(reader.document.matches(&note).count(), 2);
    assert!(!reader.document.contains(&red_png_sha256()));

    // The volume arrives: nothing is missing, and the figures load.
    install(&library, &image_volume_path(&dir.0, "missing-volume")).unwrap();
    let listed = library
        .list_packs()
        .unwrap()
        .into_iter()
        .find(|p| p.digest == installed.digest)
        .unwrap();
    assert!(listed.images_complete && listed.repair_actions.is_empty());
    assert!(listed.missing_volumes.is_empty());
    let page = library.open_page("enwiki".into(), 3).unwrap().unwrap();
    assert!(page.unavailable_images.is_empty());
    assert!(!page.html.contains("Image not installed"));
    assert!(page.html.contains(&red_png_sha256()));
}

/// REM-014.2 through the exported API: what the builder left out under an
/// accepted category is listed with that category and the note the article
/// shows, in both the desktop page and the Android reader document, and is
/// never reported as a missing image or a missing volume.
#[test]
fn an_accepted_omission_is_listed_with_its_reason_and_never_as_missing() {
    use wiki_ffi::android::{OmissionCategory, OmittedImage};
    use wiki_model::{MediaOmission, OmissionCategory as Category};
    use wiki_source::reader_document::{IMAGE_TOO_LARGE_NOTE, MAP_NOTE};
    let dir = test_dir("omitted-images");
    let library = library(&dir.0);
    let mut article = support::article(5, "Starry Night", "A painting.");
    article.rendered_html = format!(
        "<article><p>A painting.</p><img alt=\"The painting\">\
         <span class=\"foundation-image-note foundation-image-omitted\">{IMAGE_TOO_LARGE_NOTE}</span>\
         <span class=\"foundation-map-note\">{MAP_NOTE}</span></article>"
    );
    article.omitted_media = vec![
        MediaOmission {
            file: "File:Starry Night.jpg".into(),
            category: Category::TooLarge,
        },
        MediaOmission {
            file: "map:0".into(),
            category: Category::MapNotDrawn,
        },
    ];
    let pack = support::build_pack_of(&dir.0, "omissions", vec![article]);
    let installed = install(&library, &pack).unwrap();
    assert!(installed.images_complete && installed.repair_actions.is_empty());

    let expected = vec![
        OmittedImage {
            file: "File:Starry Night.jpg".into(),
            category: OmissionCategory::TooLarge,
            reason: IMAGE_TOO_LARGE_NOTE.into(),
            label: "too large to pack".into(),
        },
        OmittedImage {
            file: "map:0".into(),
            category: OmissionCategory::MapNotDrawn,
            reason: MAP_NOTE.into(),
            label: "map not drawn".into(),
        },
    ];
    let page = library.open_page("enwiki".into(), 5).unwrap().unwrap();
    assert_eq!(page.omitted_images, expected);
    assert!(page.unavailable_images.is_empty());
    assert!(page.html.contains(IMAGE_TOO_LARGE_NOTE), "{}", page.html);
    let reader = library
        .open_reader_page("enwiki".into(), 5, false)
        .unwrap()
        .unwrap();
    assert_eq!(reader.omitted_images, expected);
    assert!(reader.unavailable_images.is_empty());
    assert!(reader.document.contains(IMAGE_TOO_LARGE_NOTE));
}

#[test]
fn the_install_review_names_the_image_volume_an_article_pack_needs() {
    let dir = test_dir("review-names-volume");
    let library = library(&dir.0);
    let pack = build_image_pack(&dir.0, "review-volume");
    let reviewer = std::sync::Arc::new(support::Reviewer {
        decline: true,
        ..support::Reviewer::default()
    });
    let declined = library.install_pack_stream(
        support::source(&pack),
        reviewer.clone(),
        std::fs::metadata(&pack).unwrap().len(),
    );
    assert!(declined.is_err(), "the reviewer declined");
    let seen = reviewer.seen.lock().unwrap();
    let notice = &seen.first().expect("the review was shown").license_notice;
    assert!(
        notice.contains(
            "Its images are in image volume enwiki/images/review-volume, installed separately."
        ),
        "{notice}"
    );
    assert!(!notice.contains("No images"), "{notice}");
}

/// REM-014.4 (MOBPACK-003): a video in a pack article reaches the reader as
/// its still, drawn from the installed volume, with a note linking to the
/// file on Commons. No player, stream or remote poster survives build,
/// install or reading, and the still is credited like any other image.
#[test]
fn a_packed_video_reads_back_as_its_local_still_with_a_play_online_link() {
    let dir = test_dir("av-preview");
    let library = library(&dir.0);
    let digest = red_png_sha256();
    let online = concat!(
        "<p>Films are moving pictures.</p>",
        "<figure typeof=\"mw:File/Thumb\"><span><video poster=\"//thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/Film.webm/250px-Film.webm.jpg\" ",
        "controls=\"\" autoplay data-durationhint=\"95\" data-mwtitle=\"Film.webm\">",
        "<source src=\"//upload.wikimedia.org/wikipedia/commons/transcoded/a/ab/Film.webm/Film.webm.240p.vp9.webm\"></video></span>",
        "<figcaption>A film</figcaption></figure>",
        "<audio data-durationhint=\"88\" data-mwtitle=\"Speech.ogg\"><source src=\"//upload.wikimedia.org/a.mp3\"></audio>",
    );
    let mut page = support::article(5, "Film", "Films are moving pictures.");
    page.rendered_html = wiki_source::reader_document::sanitize_online_article_html(online);
    page.media = vec![wiki_model::MediaAsset {
        source_url: "https://upload.wikimedia.org/wikipedia/commons/a/ab/Film.webm".into(),
        mime_type: "image/png".into(),
        sha256: Some(digest.clone()),
        license: "CC BY 3.0".into(),
        creator: "Example filmmaker".into(),
        attribution: "Example filmmaker, CC BY 3.0".into(),
        is_av_preview: true,
        derivation: None,
    }];
    let lineage = "enwiki/images/av-preview".to_owned();
    let pack = wiki_pack_builder::v2_pack::article_pack(
        &support::label("av-preview", 1),
        vec![(page, vec![])],
        vec![lineage.clone()],
    )
    .unwrap();
    let pack_path = dir.0.join("av-preview.wpack");
    fs::write(&pack_path, pack.bytes(None).unwrap()).unwrap();
    let mut volume_label = support::label("av-preview-images", 1);
    volume_label.lineage = lineage;
    let volume = wiki_pack_builder::v2_pack::image_volume(
        &volume_label,
        vec![("image/png".into(), RED_PNG.to_vec())],
    )
    .unwrap();
    let volume_path = image_volume_path(&dir.0, "av-preview");
    fs::write(&volume_path, volume.bytes(None).unwrap()).unwrap();
    install(&library, &volume_path).unwrap();
    let installed = install(&library, &pack_path).unwrap();
    assert!(installed.missing_volumes.is_empty());

    let opened = library.open_page("enwiki".into(), 5).unwrap().unwrap();
    assert_eq!(opened.images.get("Film.webm"), Some(&digest));
    assert!(opened.unavailable_images.is_empty() && opened.omitted_images.is_empty());
    assert!(
        opened.attribution_html.contains("Example filmmaker")
            && opened.attribution_html.contains("CC BY 3.0"),
        "the still is not credited: {}",
        opened.attribution_html
    );
    assert_eq!(
        library.read_image(digest.clone()).unwrap().unwrap().bytes,
        RED_PNG
    );

    let reader = library
        .open_reader_page("enwiki".into(), 5, false)
        .unwrap()
        .unwrap();
    let document = &reader.document;
    assert!(
        document.contains(&format!(
            "<img src=\"https://foundation.invalid/media/{digest}\" alt=\"Video still\">"
        )),
        "{document}"
    );
    assert!(document
        .contains("Video · 1:35 · <a href=\"https://commons.wikimedia.org/wiki/File:Film.webm\""));
    assert!(document
        .contains("Audio · 1:28 · <a href=\"https://commons.wikimedia.org/wiki/File:Speech.ogg\""));
    assert!(document.contains("<figcaption>A film</figcaption>"));
    for banned in [
        "<video",
        "<audio",
        "<source",
        "autoplay",
        "transcoded",
        ".mp3",
        "thumb.wikimedia.org",
        "upload.wikimedia.org",
    ] {
        assert!(!document.contains(banned), "{banned} survived: {document}");
    }
}
