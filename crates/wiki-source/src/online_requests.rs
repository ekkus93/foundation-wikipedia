//! Construct MediaWiki Action API requests against official Wikipedia hosts.
//!
//! URL construction is not HTTP transport or endpoint authentication. The
//! eventual HTTPS client must enforce certificate validation, response size
//! limits, timeouts, redirect restrictions, and the selected offline policy.

use std::collections::BTreeMap;
use url::Url;
use wiki_model::ArticleKey;

const MAX_QUERY_BYTES: usize = 512;
const MAX_SEARCH_LIMIT: usize = 100;

/// Shared conservative navigation-title and search-input Unicode policy.
/// Keep request, response, and verified local-index boundaries consistent.
pub(crate) fn safe_navigation_text(value: &str, max_bytes: usize) -> bool {
    !value.trim().is_empty()
        && value == value.trim()
        && value.len() <= max_bytes
        && !value.chars().any(|ch| {
            let codepoint = ch as u32;
            ch.is_control()
                || (0xfdd0..=0xfdef).contains(&codepoint)
                || (codepoint & 0xfffe) == 0xfffe
                || matches!(
                    ch,
                    '\u{061c}'
                        | '\u{200b}'
                        | '\u{200e}'..='\u{200f}'
                        | '\u{2028}'..='\u{202e}'
                        | '\u{2060}'
                        | '\u{2066}'..='\u{206f}'
                        | '\u{feff}'
                )
        })
}

/// A `File:` title as Commons really names files: navigation text, except
/// that zero-width joiners and spaces (U+200B, U+2060, U+FEFF), which
/// MediaWiki keeps in titles, are allowed. Such a title only names the file
/// in an image-metadata request and is never shown as typed navigation.
fn safe_file_title(value: &str, max_bytes: usize) -> bool {
    value.starts_with("File:")
        && !value.contains('|')
        && safe_navigation_text(
            &value.replace(['\u{200b}', '\u{2060}', '\u{feff}'], "x"),
            max_bytes,
        )
        && value.len() <= max_bytes
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnlineRequestError {
    InvalidProject,
    InvalidPageId,
    InvalidRevisionId,
    InvalidSearch,
    InvalidTitle,
    InvalidLimit,
}

/// File pages per image-metadata request (the Action API's normal limit).
pub const MAX_IMAGE_TITLES: usize = 50;
/// Map-data groups in one request (one article's maps).
pub const MAX_MAP_GROUPS: usize = 50;

/// A Kartographer group ID as MediaWiki writes it: `_` and a SHA-1.
pub fn map_group_id(group: &str) -> bool {
    group.len() == 41
        && group.starts_with('_')
        && group[1..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
/// Width of the stored rendering of an SVG or a wider raster (PACK-003):
/// enough for diagram labels to stay legible when zoomed on a phone.
pub const OFFLINE_IMAGE_WIDTH: u32 = 1280;
/// Widths a pack may ask renderings at instead (owner's reduced-image packs,
/// 2026-12-05): Wikimedia's standard thumbnail steps, which its media
/// servers keep and serve without throttling.
pub const OFFLINE_IMAGE_WIDTHS: [u32; 4] = [330, 500, 960, 1280];

/// A deliberately restricted Wikipedia endpoint. This does not accept a
/// caller-controlled host, port, scheme, credentials, or URL path.
/// Other Wikimedia projects need explicit separately reviewed mappings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WikipediaRequests {
    project: String,
    api_url: String,
}

impl WikipediaRequests {
    /// Map standard <language>wiki project identifiers to official hosts.
    /// Exotic project aliases are rejected rather than guessed.
    pub fn new(project: &str) -> Result<Self, OnlineRequestError> {
        let language = project
            .strip_suffix("wiki")
            .ok_or(OnlineRequestError::InvalidProject)?;
        if !(2..=16).contains(&language.len())
            || language.starts_with('-')
            || language.ends_with('-')
            || language.contains("--")
            || !language
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(OnlineRequestError::InvalidProject);
        }
        ArticleKey {
            project: project.to_owned(),
            page_id: 1,
        }
        .validate()
        .map_err(|_| OnlineRequestError::InvalidProject)?;
        Ok(Self {
            project: project.to_owned(),
            api_url: format!("https://{language}.wikipedia.org/w/api.php"),
        })
    }

    pub fn project(&self) -> &str {
        &self.project
    }

    /// Validate a request or proposed redirect target against this exact
    /// Wikipedia project's HTTPS Action API origin and path. This is a
    /// defense-in-depth preflight, NOT TLS authentication or redirect handling.
    /// Concrete clients must still disable redirects and validate certificates.
    pub fn accepts_transport_url(&self, candidate: &str) -> bool {
        let Ok(url) = Url::parse(candidate) else {
            return false;
        };
        let expected = Url::parse(&self.api_url).expect("validated Wikipedia endpoint");
        if url.scheme() != "https"
            || url.host_str() != expected.host_str()
            || url.port().is_some()
            || url.path() != expected.path()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return false;
        }
        // Accept only URLs produced by this read-only request builder. An
        // official hostname alone is insufficient: arbitrary Action API
        // actions, duplicated parameters, and unexpected query flags must
        // never cross the network transport boundary.
        let mut parameters = BTreeMap::new();
        for (key, value) in url.query_pairs() {
            if parameters
                .insert(key.into_owned(), value.into_owned())
                .is_some()
            {
                return false;
            }
        }
        let value = |key: &str| parameters.get(key).map(String::as_str);
        let canonical = match value("action") {
            Some("query") if value("list") == Some("search") => {
                value("srsearch").and_then(|search| {
                    value("srlimit")
                        .and_then(|limit| limit.parse::<usize>().ok())
                        .and_then(|limit| self.search(search, limit).ok())
                })
            }
            Some("query") if value("prop") == Some("mapdata") => value("pageids")
                .and_then(|id| id.parse::<u64>().ok())
                .zip(value("mpdgroups"))
                .and_then(|(id, groups)| {
                    let groups: Vec<String> = groups.split('|').map(str::to_owned).collect();
                    self.map_data(id, &groups).ok()
                }),
            // Rebuilt at the width the URL asks; only the standard widths
            // rebuild, so any other width or form is refused.
            Some("query") if value("prop") == Some("imageinfo") => value("titles")
                .map(|titles| titles.split('|').map(str::to_owned).collect::<Vec<_>>())
                .zip(value("iiurlwidth").and_then(|width| width.parse::<u32>().ok()))
                .and_then(|(files, width)| self.image_metadata_at(&files, width).ok()),
            Some("query") if value("titles").is_some() => {
                value("titles").and_then(|title| self.resolve_title(title).ok())
            }
            Some("query") if value("prop") == Some("revisions") => value("pageids")
                .and_then(|id| id.parse::<u64>().ok())
                .and_then(|id| self.current_revision(id).ok()),
            Some("parse") => value("oldid")
                .and_then(|id| id.parse::<u64>().ok())
                .and_then(|id| self.rendered_revision(id).ok()),
            _ => None,
        };
        canonical.as_deref() == Some(candidate)
    }

    fn request(&self, parameters: &[(&str, String)]) -> String {
        // The base URL is built from a validated Wikipedia language label.
        let mut url = Url::parse(&self.api_url).expect("validated Wikipedia endpoint");
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("format", "json");
            query.append_pair("formatversion", "2");
            for (key, value) in parameters {
                query.append_pair(key, value);
            }
        }
        url.into()
    }

    /// Return an encoded search URL; search snippets are untrusted and should
    /// be discarded by online_search::parse_search_results.
    pub fn search(&self, text: &str, limit: usize) -> Result<String, OnlineRequestError> {
        if !safe_navigation_text(text, MAX_QUERY_BYTES) {
            return Err(OnlineRequestError::InvalidSearch);
        }
        if !(1..=MAX_SEARCH_LIMIT).contains(&limit) {
            return Err(OnlineRequestError::InvalidLimit);
        }
        Ok(self.request(&[
            ("action", "query".to_owned()),
            ("list", "search".to_owned()),
            ("srsearch", text.to_owned()),
            ("srnamespace", "0".to_owned()),
            ("srlimit", limit.to_string()),
        ]))
    }

    /// Request one title's stable page identity, following explicit redirect
    /// chains; caller must validate response edges with online_title.
    pub fn resolve_title(&self, title: &str) -> Result<String, OnlineRequestError> {
        if !safe_navigation_text(title, MAX_QUERY_BYTES) {
            return Err(OnlineRequestError::InvalidTitle);
        }
        Ok(self.request(&[
            ("action", "query".to_owned()),
            ("titles", title.to_owned()),
            ("redirects", "1".to_owned()),
        ]))
    }

    /// Request the current revision of a specific stable page ID. No title
    /// redirect resolution or silent page identity substitution is requested.
    pub fn current_revision(&self, page_id: u64) -> Result<String, OnlineRequestError> {
        self.valid_page(page_id)?;
        Ok(self.request(&[
            ("action", "query".to_owned()),
            ("prop", "revisions".to_owned()),
            ("pageids", page_id.to_string()),
            ("rvprop", "ids|timestamp".to_owned()),
            // No `rvlimit`: with it MediaWiki lists revisions and answers
            // with a `continue` token for older ones, which the strict parser
            // (correctly) refuses as partial. Without it, the reply is just
            // the latest revision and is complete (`batchcomplete`).
        ]))
    }

    /// Request rendered HTML for an exact revision. Consumers MUST join the
    /// parsed page ID, revision ID and title against pinned query metadata.
    pub fn rendered_revision(&self, revision_id: u64) -> Result<String, OnlineRequestError> {
        if revision_id == 0 || revision_id > i64::MAX as u64 {
            return Err(OnlineRequestError::InvalidRevisionId);
        }
        Ok(self.request(&[
            ("action", "parse".to_owned()),
            ("oldid", revision_id.to_string()),
            ("prop", "text".to_owned()),
            // No "[edit]" links: the reader cannot edit.
            ("disableeditsection", "1".to_owned()),
        ]))
    }

    /// Request licence, creator and file URL for up to
    /// [`MAX_IMAGE_TITLES`] `File:` pages (SRC-003 media metadata). The
    /// response is untrusted; see `rendered_media::parse_image_metadata`.
    pub fn image_metadata(&self, files: &[String]) -> Result<String, OnlineRequestError> {
        self.image_metadata_at(files, OFFLINE_IMAGE_WIDTH)
    }

    /// [`Self::image_metadata`] with renderings `width` pixels wide, one of
    /// [`OFFLINE_IMAGE_WIDTHS`].
    pub fn image_metadata_at(
        &self,
        files: &[String],
        width: u32,
    ) -> Result<String, OnlineRequestError> {
        if !OFFLINE_IMAGE_WIDTHS.contains(&width) {
            return Err(OnlineRequestError::InvalidLimit);
        }
        if files.is_empty() || files.len() > MAX_IMAGE_TITLES {
            return Err(OnlineRequestError::InvalidLimit);
        }
        if files
            .iter()
            .any(|file| !safe_file_title(file, MAX_QUERY_BYTES))
        {
            return Err(OnlineRequestError::InvalidTitle);
        }
        Ok(self.request(&[
            ("action", "query".to_owned()),
            ("prop", "imageinfo".to_owned()),
            ("titles", files.join("|")),
            // size and sha1 verify an original download; iiurlwidth asks for
            // the bounded rendering used for SVG and large rasters (PACK-003).
            ("iiprop", "url|mime|size|sha1|extmetadata".to_owned()),
            ("iiurlwidth", width.to_string()),
            (
                "iiextmetadatafilter",
                "LicenseShortName|Artist|Attribution|Credit|AttributionRequired".to_owned(),
            ),
        ]))
    }

    /// The article's interactive-map data (Kartographer GeoJSON) for exactly
    /// `groups`, the content-hashed group IDs its rendered HTML names
    /// (`data-overlays`), so the reply can only describe those maps
    /// (PACK-003). Read through the Action API, never the maps service.
    pub fn map_data(&self, page_id: u64, groups: &[String]) -> Result<String, OnlineRequestError> {
        self.valid_page(page_id)?;
        if groups.is_empty() || groups.len() > MAX_MAP_GROUPS {
            return Err(OnlineRequestError::InvalidLimit);
        }
        if !groups.iter().all(|group| map_group_id(group)) {
            return Err(OnlineRequestError::InvalidTitle);
        }
        Ok(self.request(&[
            ("action", "query".to_owned()),
            ("prop", "mapdata".to_owned()),
            ("pageids", page_id.to_string()),
            ("mpdgroups", groups.join("|")),
            ("mpdlimit", "max".to_owned()),
        ]))
    }

    fn valid_page(&self, page_id: u64) -> Result<(), OnlineRequestError> {
        if page_id > i64::MAX as u64 {
            return Err(OnlineRequestError::InvalidPageId);
        }
        ArticleKey {
            project: self.project.clone(),
            page_id,
        }
        .validate()
        .map_err(|_| OnlineRequestError::InvalidPageId)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_metadata_asks_renderings_at_a_standard_width_only() {
        let requests = WikipediaRequests::new("enwiki").unwrap();
        let files = ["File:A.png".to_owned()];
        assert!(requests
            .image_metadata(&files)
            .unwrap()
            .contains("iiurlwidth=1280"));
        assert!(requests
            .image_metadata_at(&files, 960)
            .unwrap()
            .contains("iiurlwidth=960"));
        for width in [0, 640, 1920] {
            assert_eq!(
                requests.image_metadata_at(&files, width),
                Err(OnlineRequestError::InvalidLimit)
            );
        }
    }

    #[test]
    fn the_transport_accepts_image_metadata_at_each_standard_width_only() {
        let requests = WikipediaRequests::new("enwiki").unwrap();
        let files = ["File:A.png".to_owned()];
        for width in OFFLINE_IMAGE_WIDTHS {
            let url = requests.image_metadata_at(&files, width).unwrap();
            assert!(requests.accepts_transport_url(&url), "{width}");
        }
        let usual = requests.image_metadata(&files).unwrap();
        for other in ["640", "1920", "0", "abc"] {
            let changed = usual.replace("iiurlwidth=1280", &format!("iiurlwidth={other}"));
            assert!(!requests.accepts_transport_url(&changed), "{other}");
        }
        let missing = usual.replace("&iiurlwidth=1280", "");
        assert!(!requests.accepts_transport_url(&missing));
    }
    #[test]
    fn image_metadata_names_a_file_whose_title_holds_an_invisible_joiner() {
        // A real Commons file, used by "HD 114082".
        let requests = WikipediaRequests::new("enwiki").unwrap();
        let real = ["File:HD 114082 debris disk IFS SPHERE.jpg\u{2060}.jpg".to_owned()];
        let url = requests.image_metadata(&real).unwrap();
        assert!(requests.accepts_transport_url(&url));
        for marker in ['\u{200b}', '\u{feff}'] {
            let file = [format!("File:A{marker}.png")];
            assert!(requests.image_metadata(&file).is_ok(), "{marker:?}");
        }
        // Direction overrides, separators, controls and noncharacters are
        // still refused.
        for marker in [
            '\u{061c}', '\u{200e}', '\u{202e}', '\u{2028}', '\u{2066}', '\u{0007}', '\u{fdd0}',
            '\u{ffff}',
        ] {
            let file = [format!("File:A{marker}.png")];
            assert_eq!(
                requests.image_metadata(&file),
                Err(OnlineRequestError::InvalidTitle),
                "{marker:?}"
            );
        }
    }

    use std::collections::BTreeMap;

    fn query(url: &str) -> BTreeMap<String, String> {
        Url::parse(url)
            .unwrap()
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    }

    #[test]
    fn navigation_input_rejects_noncharacters_and_invisible_controls() {
        let api = WikipediaRequests::new("enwiki").unwrap();
        for marker in [
            '\u{200b}',
            '\u{2028}',
            '\u{2060}',
            '\u{206a}',
            '\u{feff}',
            '\u{fdd0}',
            '\u{fdef}',
            '\u{fffe}',
            '\u{ffff}',
            '\u{1fffe}',
            '\u{10ffff}',
        ] {
            let text = format!("Physics{marker}");
            assert_eq!(api.search(&text, 5), Err(OnlineRequestError::InvalidSearch));
            assert_eq!(
                api.resolve_title(&text),
                Err(OnlineRequestError::InvalidTitle)
            );
        }
        for text in ["می\u{200c}روم", "क्\u{200d}ष"] {
            assert!(api.search(text, 5).is_ok());
            assert!(api.resolve_title(text).is_ok());
        }
    }

    #[test]
    fn official_origin_and_encoded_search_do_not_allow_parameter_injection() {
        let api = WikipediaRequests::new("enwiki").unwrap();
        let url = api.search("café &list=allusers", 12).unwrap();
        assert!(url.starts_with("https://en.wikipedia.org/w/api.php?"));
        let parsed = Url::parse(&url).unwrap();
        assert_eq!(parsed.scheme(), "https");
        assert_eq!(parsed.host_str(), Some("en.wikipedia.org"));
        assert_eq!(parsed.path(), "/w/api.php");
        assert_eq!(parsed.query_pairs().count(), 7);
        let params = query(&url);
        assert_eq!(params.get("srsearch").unwrap(), "café &list=allusers");
        assert_eq!(params.get("list").unwrap(), "search");
        assert_eq!(params.get("srnamespace").unwrap(), "0");
        assert_eq!(params.get("srlimit").unwrap(), "12");
        assert_eq!(params.get("formatversion").unwrap(), "2");
        assert_eq!(api.project(), "enwiki");
    }

    #[test]
    fn official_title_lookup_is_encoded_and_requires_redirect_resolution() {
        let api = WikipediaRequests::new("enwiki").unwrap();
        let lookup = api.resolve_title("Énergie &list=allusers").unwrap();
        let params = query(&lookup);
        assert_eq!(params.get("action").unwrap(), "query");
        assert_eq!(params.get("titles").unwrap(), "Énergie &list=allusers");
        assert_eq!(params.get("redirects").unwrap(), "1");
        assert!(!params.contains_key("pageids"));
        for bad in ["", " A", "A ", "A\nB", "A\0B"] {
            assert_eq!(
                api.resolve_title(bad),
                Err(OnlineRequestError::InvalidTitle)
            );
        }
        for mark in ['\u{200e}', '\u{202e}', '\u{2066}'] {
            let unsafe_title = format!("Physics{mark}");
            assert_eq!(
                api.resolve_title(&unsafe_title),
                Err(OnlineRequestError::InvalidTitle)
            );
        }
        for title in ["الفيزياء", "פיזיקה"] {
            let lookup = query(&api.resolve_title(title).unwrap());
            assert_eq!(lookup.get("titles").map(String::as_str), Some(title));
        }
    }

    #[test]
    fn search_rejects_directional_spoofing_but_accepts_rtl_language() {
        let api = WikipediaRequests::new("enwiki").unwrap();
        for mark in [
            '\u{061c}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}',
        ] {
            let unsafe_search = format!("Physics{mark}");
            assert_eq!(
                api.search(&unsafe_search, 1),
                Err(OnlineRequestError::InvalidSearch)
            );
        }
        for term in ["الفيزياء", "פיזיקה"] {
            let parameters = query(&api.search(term, 1).unwrap());
            assert_eq!(parameters.get("srsearch").map(String::as_str), Some(term));
        }
        let unsafe_url = api
            .search("Physics", 1)
            .unwrap()
            .replace("srsearch=Physics", "srsearch=Physics%E2%80%AE");
        assert!(!api.accepts_transport_url(&unsafe_url));
    }

    #[test]
    fn map_data_is_read_for_exact_groups_through_the_action_api() {
        let api = WikipediaRequests::new("simplewiki").unwrap();
        let group = "_477ba0a3c627b1ed526835dae69bd369beac7de4".to_owned();
        let url = api.map_data(5246, std::slice::from_ref(&group)).unwrap();
        let parameters = query(&url);
        assert_eq!(parameters.get("prop").unwrap(), "mapdata");
        assert_eq!(parameters.get("pageids").unwrap(), "5246");
        assert_eq!(parameters.get("mpdgroups").unwrap(), &group);
        assert!(url.starts_with("https://simple.wikipedia.org/w/api.php?"));
        assert!(api.accepts_transport_url(&url));
        for bad in [
            "",
            "_xyz",
            "477ba0a3c627b1ed526835dae69bd369beac7de4_",
            "_477BA0A3C627B1ED526835DAE69BD369BEAC7DE4",
        ] {
            assert_eq!(
                api.map_data(5246, &[bad.to_owned()]),
                Err(OnlineRequestError::InvalidTitle),
                "{bad}"
            );
        }
        assert_eq!(
            api.map_data(5246, &[]),
            Err(OnlineRequestError::InvalidLimit)
        );
        // Only the canonical request crosses the transport.
        assert!(!api.accepts_transport_url(&url.replace("mpdlimit=max", "mpdlimit=1")));
        assert!(!api.accepts_transport_url(&format!("{url}&mpdgroups=_0")));
    }

    #[test]
    fn stable_page_and_exact_revision_requests_are_distinct() {
        let api = WikipediaRequests::new("simplewiki").unwrap();
        let current = query(&api.current_revision(42).unwrap());
        assert_eq!(current.get("pageids").unwrap(), "42");
        assert_eq!(current.get("rvprop").unwrap(), "ids|timestamp");
        assert!(
            !current.contains_key("rvlimit"),
            "rvlimit makes MediaWiki return a continuation the parser refuses"
        );
        assert_eq!(current.get("action").unwrap(), "query");
        assert!(!current.contains_key("redirects"));
        let rendered = query(&api.rendered_revision(300).unwrap());
        assert_eq!(rendered.get("oldid").unwrap(), "300");
        assert_eq!(rendered.get("action").unwrap(), "parse");
        assert_eq!(rendered.get("prop").unwrap(), "text");
        assert!(!rendered.contains_key("pageids"));
    }

    #[test]
    fn rejects_unsafe_projects_queries_and_numeric_identities() {
        for project in [
            "",
            "wiki",
            "ENwiki",
            "en.wikipedia.orgwiki",
            "en_wiki",
            "en--wiki",
            "-enwiki",
            "en-wiki",
            "enwiki\n",
            "enwiki.example",
            "enwikidata",
        ] {
            assert_eq!(
                WikipediaRequests::new(project),
                Err(OnlineRequestError::InvalidProject),
                "{project:?}"
            );
        }
        let api = WikipediaRequests::new("enwiki").unwrap();
        for search in ["", "  ", " A", "A ", "A\nB", "A\0B"] {
            assert_eq!(
                api.search(search, 1),
                Err(OnlineRequestError::InvalidSearch)
            );
        }
        assert_eq!(
            api.search(&"x".repeat(MAX_QUERY_BYTES + 1), 1),
            Err(OnlineRequestError::InvalidSearch)
        );
        assert_eq!(
            api.search("Physics", 0),
            Err(OnlineRequestError::InvalidLimit)
        );
        assert_eq!(
            api.search("Physics", 101),
            Err(OnlineRequestError::InvalidLimit)
        );
        assert_eq!(
            api.current_revision(0),
            Err(OnlineRequestError::InvalidPageId)
        );
        assert_eq!(
            api.current_revision(i64::MAX as u64 + 1),
            Err(OnlineRequestError::InvalidPageId)
        );
        assert_eq!(
            api.rendered_revision(0),
            Err(OnlineRequestError::InvalidRevisionId)
        );
        assert_eq!(
            api.rendered_revision(i64::MAX as u64 + 1),
            Err(OnlineRequestError::InvalidRevisionId)
        );
    }

    #[test]
    fn transport_url_policy_rejects_origin_path_and_credential_substitution() {
        let api = WikipediaRequests::new("enwiki").unwrap();
        let valid = api.current_revision(42).unwrap();
        assert!(api.accepts_transport_url(&valid));
        assert!(api.accepts_transport_url(&api.search("Physics", 3).unwrap()));
        assert!(api.accepts_transport_url(&api.resolve_title("Physics").unwrap()));
        assert!(api.accepts_transport_url(&api.rendered_revision(333).unwrap()));
        for unsafe_url in [
            "http://en.wikipedia.org/w/api.php?action=query",
            "https://en.wikipedia.org.evil.example/w/api.php?action=query",
            "https://de.wikipedia.org/w/api.php?action=query",
            "https://en.wikipedia.org:444/w/api.php?action=query",
            "https://user:pass@en.wikipedia.org/w/api.php?action=query",
            "https://en.wikipedia.org/wiki/Physics?action=query",
            "https://en.wikipedia.org/w/api.php?action=query#fragment",
            "https://en.wikipedia.org/w/api.php?action=delete",
            "https://en.wikipedia.org/w/api.php?action=query&format=json&formatversion=2&list=allusers",
            "https://en.wikipedia.org/w/api.php?action=query&format=json&formatversion=2&list=search&srsearch=Physics&srnamespace=0&srlimit=1&uselang=en",
            "https://en.wikipedia.org/w/api.php?action=query&format=json&formatversion=2&list=search&srsearch=Physics&srnamespace=0&srlimit=1&srlimit=2",
            "https://en.wikipedia.org/w/api.php",
            "file:///w/api.php",
            "not-a-url",
        ] {
            assert!(
                !api.accepts_transport_url(unsafe_url),
                "unsafe candidate accepted: {unsafe_url}"
            );
        }
    }
}
