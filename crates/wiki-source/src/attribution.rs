//! The attribution section of an offline article page (SEC-002).
//!
//! Wikipedia text is shared under CC BY-SA 4.0, which requires credit,
//! a licence link and a note of changes, and images carry their own
//! creators and licences. The pack holds all of that, so the section is
//! built from the stored article alone and works with no Internet. Every
//! string comes from untrusted metadata and is escaped; every link is a
//! plain `https` URL built here or checked here.

use wiki_model::{Article, MediaAsset, MediaDerivation};

use crate::reader_document::escape_text;

/// Licence of Wikipedia article text, used when no pack states one.
/// `Article` records no licence of its own; the pack manifest states it
/// for the whole pack as an SPDX identifier.
pub const ARTICLE_LICENSE: &str = "CC BY-SA 4.0";
/// SPDX identifier of [`ARTICLE_LICENSE`].
pub const ARTICLE_LICENSE_SPDX: &str = "CC-BY-SA-4.0";

/// Display name and deed link for the SPDX text licences a Wikipedia pack
/// can carry. Any other identifier is shown as the pack wrote it, unlinked.
const KNOWN_TEXT_LICENSES: &[(&str, &str, &str)] = &[
    (
        "CC-BY-SA-4.0",
        "CC BY-SA 4.0",
        "https://creativecommons.org/licenses/by-sa/4.0/",
    ),
    (
        "CC-BY-SA-3.0",
        "CC BY-SA 3.0",
        "https://creativecommons.org/licenses/by-sa/3.0/",
    ),
    (
        "CC-BY-4.0",
        "CC BY 4.0",
        "https://creativecommons.org/licenses/by/4.0/",
    ),
    (
        "CC0-1.0",
        "CC0 1.0",
        "https://creativecommons.org/publicdomain/zero/1.0/",
    ),
    (
        "GFDL-1.3-or-later",
        "GFDL 1.3 or later",
        "https://www.gnu.org/licenses/fdl-1.3.html",
    ),
];

/// The display name of a known SPDX text licence, e.g. `CC BY-SA 4.0`.
pub fn text_license_name(spdx: &str) -> Option<&'static str> {
    KNOWN_TEXT_LICENSES
        .iter()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(spdx.trim()))
        .map(|(_, name, _)| *name)
}

/// Longest SPDX identifier shown in a plain-text notice; the manifest
/// format already refuses longer ones.
const MAX_NOTICE_SPDX: usize = 64;

/// Longest image-volume name shown in a plain-text notice.
const MAX_NOTICE_VOLUME: usize = 128;
/// Image volumes named before the rest are summarised as "and N more".
const NOTICE_VOLUMES_LISTED: usize = 3;

/// The pack-level licence notice for an install review, as plain text
/// (the UI escapes it): the text licence the manifest states, how many
/// images the pack credits, and which image volumes hold the rest of its
/// figures (REM-014). Shown before anything is installed.
pub fn pack_license_notice(text_spdx: &str, media: u64, image_volumes: &[String]) -> String {
    let spdx = text_spdx.trim();
    let text = match text_license_name(spdx) {
        Some(name) => format!("Article text: {name}."),
        None if spdx.is_empty() => "Article text: no licence stated by this pack.".to_owned(),
        None => {
            let shown: String = spdx
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_NOTICE_SPDX)
                .collect();
            format!("Article text: licence named {shown} by this pack.")
        }
    };
    let images = match media {
        0 if !image_volumes.is_empty() => String::new(),
        0 => " No images.".to_owned(),
        1 => " 1 image, credited with its creator and licence.".to_owned(),
        n => format!(" {n} images, each credited with its creator and licence."),
    };
    let volumes = volumes_sentence(image_volumes, media > 0);
    format!("{text}{images}{volumes} Credits are shown at the end of every article.")
}

/// " Its images are in image volume X, installed separately." for the
/// image volumes an article pack needs; empty when it needs none.
fn volumes_sentence(image_volumes: &[String], has_own_images: bool) -> String {
    let which = if has_own_images {
        "Its other images"
    } else {
        "Its images"
    };
    let shown = |volume: &String| -> String {
        volume
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_NOTICE_VOLUME)
            .collect()
    };
    match image_volumes {
        [] => String::new(),
        [one] => format!(
            " {which} are in image volume {}, installed separately.",
            shown(one)
        ),
        all => {
            let listed: Vec<String> = all.iter().take(NOTICE_VOLUMES_LISTED).map(shown).collect();
            let rest = all.len() - listed.len();
            let names = if rest == 0 {
                let (last, first) = listed.split_last().expect("two or more volumes");
                format!("{} and {last}", first.join(", "))
            } else {
                format!("{} and {rest} more", listed.join(", "))
            };
            format!(
                " {which} are in {} image volumes, installed separately: {names}.",
                all.len()
            )
        }
    }
}

/// The licence sentence fragment for an SPDX identifier: a linked name for
/// a known licence, the escaped identifier otherwise, and a plain notice
/// when the pack states none.
fn text_license_html(spdx: Option<&str>) -> String {
    let Some(spdx) = spdx.map(str::trim).filter(|id| !id.is_empty()) else {
        return "a licence this pack does not state".to_owned();
    };
    match KNOWN_TEXT_LICENSES
        .iter()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(spdx))
    {
        Some((_, name, url)) => link(url, name),
        None => format!("the licence the pack names as {}", escape_text(spdx)),
    }
}

/// The text licence of a pack as plain text for a notices screen: the
/// display name and deed link of a known SPDX identifier, the identifier
/// itself (control characters removed, cut at 64 characters) for another
/// one, and a plain statement when the pack names none. Same facts as the
/// licence sentence of [`attribution_section_for_license`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLicenseNotice {
    /// e.g. `CC BY-SA 4.0`, or `the licence the pack names as MIT`, or
    /// `a licence this pack does not state`.
    pub name: String,
    /// The deed link of a known licence; `None` otherwise.
    pub link: Option<String>,
}

/// See [`TextLicenseNotice`].
pub fn text_license_notice(spdx: Option<&str>) -> TextLicenseNotice {
    let Some(spdx) = spdx.map(str::trim).filter(|id| !id.is_empty()) else {
        return TextLicenseNotice {
            name: "a licence this pack does not state".to_owned(),
            link: None,
        };
    };
    match KNOWN_TEXT_LICENSES
        .iter()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(spdx))
    {
        Some((_, name, url)) => TextLicenseNotice {
            name: (*name).to_owned(),
            link: Some((*url).to_owned()),
        },
        None => {
            let shown: String = spdx
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_NOTICE_SPDX)
                .collect();
            TextLicenseNotice {
                name: format!("the licence the pack names as {shown}"),
                link: None,
            }
        }
    }
}

/// One image credit as plain text, worded as in the article's media
/// credits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaCreditNotice {
    /// Wikimedia file name, `Map` for a drawn map, empty if unknown.
    pub file: String,
    /// `Creator not stated` when the pack gives none.
    pub creator: String,
    /// `licence not stated` when the pack gives none.
    pub license: String,
    /// The file's page on Commons or Wikipedia, or the stored `https`
    /// link; `None` when there is no safe link.
    pub source_link: Option<String>,
    /// What the pack did to the image, if anything.
    pub note: Option<String>,
}

/// The notice for one stored credit. Nothing is escaped: the caller shows
/// it as text.
pub fn media_credit_notice(
    source_url: &str,
    creator: &str,
    license: &str,
    derivation: Option<MediaDerivation>,
) -> MediaCreditNotice {
    let creator = creator.trim();
    let license = license.trim();
    let file = match crate::media_download::media_file_name(source_url) {
        Some(name) => name,
        None if derivation == Some(MediaDerivation::RenderedMap) => "Map".to_owned(),
        None => String::new(),
    };
    MediaCreditNotice {
        file,
        creator: if creator.is_empty() {
            "Creator not stated".to_owned()
        } else {
            creator.to_owned()
        },
        license: if license.is_empty() {
            "licence not stated".to_owned()
        } else {
            license.to_owned()
        },
        source_link: source_url_link(source_url),
        note: derivation.map(|d| derivation_note(d).to_owned()),
    }
}

/// Shown at the end of every offline article.
pub const NON_AFFILIATION: &str = "This app is not made by or affiliated with the Wikimedia \
Foundation. Wikipedia is a trademark of the Wikimedia Foundation.";

/// What the pack did to an image, in plain words.
pub fn derivation_note(derivation: MediaDerivation) -> &'static str {
    match derivation {
        MediaDerivation::LosslessWebp => "Converted to WebP without loss of quality.",
        MediaDerivation::FirstFrameStill => {
            "First frame of an animation; the animation is online only."
        }
        MediaDerivation::SanitizedSvg => {
            "Vector image with scripts and editor data removed; the drawing is unchanged."
        }
        MediaDerivation::RenderedMap => "Map drawn by this pack from open map data.",
        MediaDerivation::LossyJpeg => {
            "Photo re-compressed as JPEG to save space; slightly lower quality than the original."
        }
        MediaDerivation::EmbeddedPng => "Image taken unchanged from the vector file that held it.",
    }
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.replace(' ', "_").bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~(),!*:".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn wiki_code(code: &str) -> Option<&str> {
    (!code.is_empty()
        && code.len() <= 32
        && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    .then_some(code)
}

/// The Commons or Wikipedia page describing the file behind an
/// `upload.wikimedia.org` URL.
fn file_page(source_url: &str) -> Option<String> {
    let name = crate::media_download::media_file_name(source_url)?;
    let url = url::Url::parse(source_url).ok()?;
    let wiki = url.path_segments()?.nth(1)?;
    let host = if wiki == "commons" {
        "commons.wikimedia.org".to_owned()
    } else {
        format!("{}.wikipedia.org", wiki_code(wiki)?)
    };
    Some(format!(
        "https://{host}/wiki/File:{}",
        percent_encode(&name)
    ))
}

/// The link shown for an asset's source: its file page, or the stored
/// URL itself when it is a plain `https` link (a drawn map's place).
fn source_link(asset: &MediaAsset) -> Option<String> {
    source_url_link(&asset.source_url)
}

fn source_url_link(source_url: &str) -> Option<String> {
    if let Some(page) = file_page(source_url) {
        return Some(page);
    }
    let url = url::Url::parse(source_url).ok()?;
    (url.scheme() == "https" && url.host_str().is_some()).then(|| url.to_string())
}

fn link(url: &str, text: &str) -> String {
    format!(
        "<a href=\"{}\" rel=\"noopener noreferrer nofollow\">{}</a>",
        escape_text(url),
        escape_text(text)
    )
}

fn credit(asset: &MediaAsset) -> String {
    let creator = asset.creator.trim();
    let license = asset.license.trim();
    let mut text = String::from("<li>");
    match crate::media_download::media_file_name(&asset.source_url) {
        Some(name) => text.push_str(&format!("<strong>{}</strong>: ", escape_text(&name))),
        None if asset.derivation == Some(MediaDerivation::RenderedMap) => {
            text.push_str("<strong>Map</strong>: ");
        }
        None => {}
    }
    text.push_str(&format!(
        "{} · {}",
        if creator.is_empty() {
            "Creator not stated".to_owned()
        } else {
            escape_text(creator)
        },
        if license.is_empty() {
            "licence not stated".to_owned()
        } else {
            escape_text(license)
        },
    ));
    if let Some(url) = source_link(asset) {
        text.push_str(&format!(" · {}", link(&url, "Source")));
    }
    if let Some(derivation) = asset.derivation {
        text.push_str(&format!(
            " <span class=\"foundation-attribution-note\">{}</span>",
            derivation_note(derivation)
        ));
    }
    text.push_str("</li>");
    text
}

/// The attribution section for `article`, as a block of HTML for the end
/// of the page: licence, revision and history links, one credit per
/// image the pack holds, and the non-affiliation line. The text licence is
/// [`ARTICLE_LICENSE`]; use [`attribution_section_for_license`] when the
/// pack states one.
pub fn attribution_section(article: &Article) -> String {
    attribution_section_for_license(article, Some(ARTICLE_LICENSE_SPDX))
}

/// [`attribution_section`] with the text licence the pack manifest states
/// (an SPDX identifier), or `None` when it states none.
pub fn attribution_section_for_license(article: &Article, text_spdx: Option<&str>) -> String {
    let mut out = String::from("<section class=\"foundation-attribution\"><h2>Attribution</h2>");
    let title = percent_encode(&article.title);
    let wikipedia = wiki_code(&article.language).filter(|_| !article.title.is_empty());
    out.push_str(&format!(
        "<p>Text of this article is from Wikipedia and available under {}.",
        text_license_html(text_spdx)
    ));
    if let Some(code) = wikipedia {
        let base = format!("https://{code}.wikipedia.org/w/index.php?title={title}");
        out.push_str(&format!(
            " Revision {} · {} · {}.",
            article.revision.revision_id,
            link(
                &format!("{base}&oldid={}", article.revision.revision_id),
                "View this revision"
            ),
            link(
                &format!("{base}&action=history"),
                "Page history and contributors"
            ),
        ));
    }
    out.push_str(" This offline copy may differ in layout from the original.</p>");
    if !article.media.is_empty() {
        out.push_str("<h3>Media credits</h3><ul>");
        for asset in &article.media {
            out.push_str(&credit(asset));
        }
        out.push_str("</ul>");
    }
    out.push_str(&format!(
        "<p class=\"foundation-attribution-note\">{}</p></section>",
        escape_text(NON_AFFILIATION)
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiki_model::{ArticleKey, Revision};

    fn asset(url: &str, creator: &str, derivation: Option<MediaDerivation>) -> MediaAsset {
        MediaAsset {
            source_url: url.into(),
            mime_type: "image/webp".into(),
            sha256: Some("a".repeat(64)),
            license: "CC BY-SA 4.0".into(),
            creator: creator.into(),
            attribution: String::new(),
            is_av_preview: false,
            derivation,
        }
    }

    fn article(media: Vec<MediaAsset>) -> Article {
        Article {
            schema_version: 1,
            key: ArticleKey {
                project: "enwiki".into(),
                page_id: 7,
            },
            revision: Revision {
                revision_id: 42,
                timestamp: "2026-01-01T00:00:00Z".into(),
                content_sha256: "0".repeat(64),
            },
            title: "Pythagorean theorem".into(),
            display_title: "Pythagorean theorem".into(),
            language: "en".into(),
            namespace: 0,
            aliases: vec![],
            wikidata_id: None,
            lead: vec![],
            sections: vec![],
            references: vec![],
            links: vec![],
            media,
            rendered_html: String::new(),
            is_disambiguation: false,
            omitted_media: Vec::new(),
        }
    }

    const COMMONS: &str =
        "https://upload.wikimedia.org/wikipedia/commons/a/ab/Hypotenuse%20%26x.svg";

    #[test]
    fn the_licence_the_pack_states_is_shown() {
        let art = article(vec![]);
        let html = attribution_section_for_license(&art, Some("CC-BY-SA-3.0"));
        assert!(html.contains(">CC BY-SA 3.0</a>"));
        assert!(html.contains("https://creativecommons.org/licenses/by-sa/3.0/"));
        assert!(!html.contains("4.0"));

        let lower = attribution_section_for_license(&art, Some("cc0-1.0"));
        assert!(lower.contains(">CC0 1.0</a>"));

        let other = attribution_section_for_license(&art, Some("MIT"));
        assert!(other.contains("the licence the pack names as MIT."));
        assert!(!other.contains("creativecommons.org"));

        for missing in [None, Some(""), Some("  ")] {
            let none = attribution_section_for_license(&art, missing);
            assert!(none.contains("a licence this pack does not state"));
            assert!(!none.contains("creativecommons.org"));
        }
    }

    #[test]
    fn the_install_review_notice_names_the_licence_and_image_credits() {
        assert_eq!(
            pack_license_notice("CC-BY-SA-4.0", 12, &[]),
            "Article text: CC BY-SA 4.0. 12 images, each credited with its creator and \
licence. Credits are shown at the end of every article."
        );
        assert!(pack_license_notice("cc-by-sa-3.0", 1, &[])
            .starts_with("Article text: CC BY-SA 3.0. 1 image, credited"));
        assert!(pack_license_notice("MIT", 0, &[])
            .starts_with("Article text: licence named MIT by this pack. No images."));
        assert!(pack_license_notice("", 0, &[]).contains("no licence stated"));
        let odd = pack_license_notice(&format!("a\u{7}b{}", "c".repeat(100)), 0, &[]);
        assert!(!odd.contains('\u{7}'));
        assert!(!odd.contains(&"c".repeat(64)));
    }

    #[test]
    fn an_article_pack_names_the_image_volumes_its_figures_need() {
        let one = pack_license_notice("CC-BY-SA-4.0", 0, &["enwiki/images/biology/02".to_owned()]);
        assert_eq!(
            one,
            "Article text: CC BY-SA 4.0. Its images are in image volume \
enwiki/images/biology/02, installed separately. Credits are shown at the end of every article."
        );
        assert!(!one.contains("No images"));

        let two: Vec<String> = ["enwiki/images/a/01", "enwiki/images/a/02"]
            .map(str::to_owned)
            .to_vec();
        assert!(pack_license_notice("CC-BY-SA-4.0", 0, &two).contains(
            "Its images are in 2 image volumes, installed separately: \
enwiki/images/a/01 and enwiki/images/a/02."
        ));

        let many: Vec<String> = (1..=7).map(|n| format!("enwiki/images/a/{n:02}")).collect();
        let listed = pack_license_notice("CC-BY-SA-4.0", 0, &many);
        assert!(listed.contains(
            "Its images are in 7 image volumes, installed separately: \
enwiki/images/a/01, enwiki/images/a/02, enwiki/images/a/03 and 4 more."
        ));

        // A pack with images of its own still credits them first.
        assert!(pack_license_notice("CC-BY-SA-4.0", 3, &two).starts_with(
            "Article text: CC BY-SA 4.0. 3 images, each credited with its creator \
and licence. Its other images are in 2 image volumes"
        ));

        // Control characters in a volume name are dropped; long names are cut.
        let odd = pack_license_notice("CC-BY-SA-4.0", 0, &[format!("a\u{7}b{}", "c".repeat(300))]);
        assert!(!odd.contains('\u{7}'));
        assert!(!odd.contains(&"c".repeat(129)));
    }

    #[test]
    fn a_hostile_licence_identifier_is_escaped_and_unlinked() {
        let html = attribution_section_for_license(
            &article(vec![]),
            Some("<script>x</script><a href=\"javascript:y\">"),
        );
        assert!(!html.contains("<script"));
        assert!(!html.contains("javascript:y\">"));
        assert!(html.contains("&lt;script&gt;"));
        assert_eq!(html.matches("<a ").count(), 2, "revision and history only");
    }

    #[test]
    fn licence_revision_history_and_non_affiliation_are_shown() {
        let html = attribution_section(&article(vec![]));
        assert!(html.contains("https://creativecommons.org/licenses/by-sa/4.0/"));
        assert!(html.contains(
            "https://en.wikipedia.org/w/index.php?title=Pythagorean_theorem&amp;oldid=42"
        ));
        assert!(html.contains("title=Pythagorean_theorem&amp;action=history"));
        assert!(html.contains("not made by or affiliated with the Wikimedia Foundation"));
        assert!(!html.contains("Media credits"));
    }

    #[test]
    fn every_image_is_credited_with_its_file_page_and_derivation() {
        let media = vec![
            asset(COMMONS, "Émilie", Some(MediaDerivation::SanitizedSvg)),
            asset(
                "https://upload.wikimedia.org/wikipedia/en/1/12/Local.png",
                "B",
                Some(MediaDerivation::LosslessWebp),
            ),
            asset(
                "https://upload.wikimedia.org/wikipedia/commons/2/2a/Anim.gif",
                "C",
                Some(MediaDerivation::FirstFrameStill),
            ),
            asset(
                "https://upload.wikimedia.org/wikipedia/commons/3/3a/Plain.jpg",
                "D",
                None,
            ),
        ];
        let html = attribution_section(&article(media));
        assert_eq!(html.matches("<li>").count(), 4, "{html}");
        assert!(html.contains("https://commons.wikimedia.org/wiki/File:Hypotenuse_%26x.svg"));
        assert!(html.contains("https://en.wikipedia.org/wiki/File:Local.png"));
        assert!(html.contains("Émilie"));
        for derivation in [
            MediaDerivation::SanitizedSvg,
            MediaDerivation::LosslessWebp,
            MediaDerivation::FirstFrameStill,
        ] {
            assert!(html.contains(derivation_note(derivation)), "{html}");
        }
        assert_eq!(html.matches("Converted to WebP").count(), 1);
    }

    #[test]
    fn drawn_maps_are_credited_with_their_own_creator_and_licence() {
        let mut map = asset(
            "https://www.openstreetmap.org/?mlat=1.00000&mlon=2.00000#map=7/1.00000/2.00000",
            "OpenStreetMap contributors",
            Some(MediaDerivation::RenderedMap),
        );
        map.license = "ODbL 1.0".into();
        let html = attribution_section(&article(vec![map]));
        assert!(html.contains("<strong>Map</strong>: OpenStreetMap contributors · ODbL 1.0"));
        assert!(html.contains("href=\"https://www.openstreetmap.org/?mlat=1.00000"));
        assert!(html.contains("Map drawn by this pack from open map data."));
    }

    #[test]
    fn untrusted_metadata_is_escaped_and_bad_links_are_dropped() {
        let mut hostile = asset(
            "javascript:alert(1)",
            "<script>alert(1)</script>\"><img src=x onerror=y>",
            None,
        );
        hostile.license = "<b>free</b>".into();
        let mut art = article(vec![hostile, asset("", "", None)]);
        art.title = "A\"><script>".into();
        art.language = "en\"><x".into();
        let html = attribution_section(&art);
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<img"), "{html}");
        assert!(!html.contains("<b>"), "{html}");
        assert!(!html.contains("javascript:"), "{html}");
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("Creator not stated"));
        assert!(
            !html.contains("wikipedia.org/w/index.php"),
            "bad language: no links"
        );
        assert_eq!(html.matches("<a ").count(), 1, "only the licence link");
    }

    #[test]
    fn the_notices_screen_words_licences_and_credits_like_the_article() {
        let known = text_license_notice(Some("cc-by-sa-4.0"));
        assert_eq!(known.name, "CC BY-SA 4.0");
        assert_eq!(
            known.link.as_deref(),
            Some("https://creativecommons.org/licenses/by-sa/4.0/")
        );
        let other = text_license_notice(Some("MIT\u{7}"));
        assert_eq!(other.name, "the licence the pack names as MIT");
        assert_eq!(other.link, None);
        for none in [None, Some(""), Some("  ")] {
            assert_eq!(
                text_license_notice(none).name,
                "a licence this pack does not state"
            );
        }

        let url = "https://upload.wikimedia.org/wikipedia/commons/8/8a/Right_triangle.svg";
        let svg = media_credit_notice(
            url,
            " Gustavb ",
            "CC BY-SA 3.0",
            Some(MediaDerivation::SanitizedSvg),
        );
        assert_eq!(svg.file, "Right_triangle.svg");
        assert_eq!(svg.creator, "Gustavb");
        assert_eq!(
            svg.source_link.as_deref(),
            Some("https://commons.wikimedia.org/wiki/File:Right_triangle.svg")
        );
        assert_eq!(
            svg.note.as_deref(),
            Some(derivation_note(MediaDerivation::SanitizedSvg))
        );
        let map = media_credit_notice(
            "https://www.openstreetmap.org/#map=5/1/2",
            "",
            "",
            Some(MediaDerivation::RenderedMap),
        );
        assert_eq!(map.file, "Map");
        assert_eq!(map.creator, "Creator not stated");
        assert_eq!(map.license, "licence not stated");
        let unsafe_link = media_credit_notice("javascript:alert(1)", "A", "B", None);
        assert_eq!(unsafe_link.source_link, None);
        assert_eq!(unsafe_link.note, None);
    }
}
