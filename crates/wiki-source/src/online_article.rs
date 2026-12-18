//! Fail-closed joins for MediaWiki Action API revision metadata and rendered HTML.
//!
//! Transport must fetch revision metadata from the selected official wiki and
//! render that exact oldid. Parsing these two responses does not authenticate
//! the endpoint, acquire mandatory media, or authorize AI citation evidence.

use serde_json::Value;
use wiki_model::ArticleKey;

const MAX_METADATA_BYTES: usize = 1024 * 1024;
const MAX_RENDERED_BYTES: usize = 8 * 1024 * 1024;
const MAX_TITLE_BYTES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineRevision {
    pub key: ArticleKey,
    pub title: String,
    pub namespace: i32,
    pub revision_id: u64,
    pub timestamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineRenderedRevision {
    pub revision: OnlineRevision,
    /// Sanitized HTML only. Mandatory media and embedded resources are NOT
    /// authenticated, stored, or offline-qualified by this adapter.
    pub html: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnlineArticleError {
    ResponseTooLarge,
    InvalidResponse,
    ApiError,
    InvalidIdentity,
    MissingPage,
    RedirectNeedsResolution,
    /// The page ID or revision ID is not the pinned one: the page was
    /// re-created or the revision replaced.
    RevisionMismatch,
    /// The page and revision IDs are the pinned ones but the title or
    /// namespace is not an acceptable identity for them (owner decision 10).
    IdentityMismatch,
    UnsafeHtml,
}

fn parse_response(body: &str, bound: usize) -> Result<Value, OnlineArticleError> {
    if body.len() > bound {
        return Err(OnlineArticleError::ResponseTooLarge);
    }
    let value: Value =
        crate::strict_json::parse(body).map_err(|_| OnlineArticleError::InvalidResponse)?;
    if !value.is_object() {
        return Err(OnlineArticleError::InvalidResponse);
    }
    if value.get("error").is_some() {
        return Err(OnlineArticleError::ApiError);
    }
    if value.get("continue").is_some()
        || value
            .get("batchcomplete")
            .is_some_and(|flag| flag.as_bool() != Some(true))
    {
        // A partial/multi-page response is not sufficient for revision pinning.
        return Err(OnlineArticleError::InvalidResponse);
    }
    Ok(value)
}

fn valid_title(title: &str) -> bool {
    crate::online_requests::safe_navigation_text(title, MAX_TITLE_BYTES)
}

pub(crate) fn valid_utc_timestamp(stamp: &str) -> bool {
    let b = stamp.as_bytes();
    // MediaWiki rvprop=timestamp returns ISO 8601 whole-second UTC.
    // This checks the syntax and coarse ranges; it does not certify a source clock.
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
        || !b
            .iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 4 | 7 | 10 | 13 | 16 | 19) || c.is_ascii_digit())
    {
        return false;
    }
    let number = |start: usize, end: usize| stamp[start..end].parse::<u32>().unwrap_or(0);
    let year = number(0, 4);
    let month = number(5, 7);
    let day = number(8, 10);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    year > 0
        && (1..=days).contains(&day)
        && number(11, 13) <= 23
        && number(14, 16) <= 59
        && number(17, 19) <= 59
}

/// Validate a single page's latest revision returned by
/// 'action=query&prop=revisions&rvprop=ids|timestamp&
/// pageids=<id>&formatversion=2&format=json'.
///
/// The requested page is an identity precondition, not a title-based lookup.
/// Redirect pages require a separate explicit resolution step; never silently
/// bind an alias page's revision to an unrelated canonical article.
pub fn parse_current_revision(
    body: &str,
    project: &str,
    requested_page_id: u64,
) -> Result<OnlineRevision, OnlineArticleError> {
    let key = ArticleKey {
        project: project.to_owned(),
        page_id: requested_page_id,
    };
    key.validate()
        .map_err(|_| OnlineArticleError::InvalidIdentity)?;
    if requested_page_id > i64::MAX as u64 {
        return Err(OnlineArticleError::InvalidIdentity);
    }
    let value = parse_response(body, MAX_METADATA_BYTES)?;
    // A normalized redirect alias is not proof that the requested page ID
    // identifies the returned article. Resolve redirects explicitly before
    // accepting a revision-pinned response.
    let query = value
        .get("query")
        .ok_or(OnlineArticleError::InvalidResponse)?;
    // A page-ID request does not ask for title normalization, redirects or
    // interwiki resolution. Never accept unrequested alias metadata as proof
    // that a matching page ID identifies the requested revision.
    if ["redirects", "normalized", "interwiki"]
        .iter()
        .any(|field| query.get(*field).is_some())
    {
        return Err(OnlineArticleError::RedirectNeedsResolution);
    }
    let pages = query
        .get("pages")
        .and_then(Value::as_array)
        .ok_or(OnlineArticleError::InvalidResponse)?;
    if pages.len() != 1 {
        return Err(OnlineArticleError::InvalidResponse);
    }
    let page = &pages[0];
    if page.get("missing").is_some() || page.get("invalid").is_some() {
        return Err(OnlineArticleError::MissingPage);
    }
    if page.get("redirect").is_some() {
        return Err(OnlineArticleError::RedirectNeedsResolution);
    }
    if page.get("pageid").and_then(Value::as_u64) != Some(requested_page_id) {
        return Err(OnlineArticleError::InvalidIdentity);
    }
    let title = page
        .get("title")
        .and_then(Value::as_str)
        .filter(|title| valid_title(title))
        .ok_or(OnlineArticleError::InvalidIdentity)?;
    let namespace = page
        .get("ns")
        .and_then(Value::as_i64)
        .and_then(|ns| i32::try_from(ns).ok())
        .ok_or(OnlineArticleError::InvalidIdentity)?;
    // This reader supports mainspace articles only. Enforce it at the parser
    // boundary as well as in the higher-level navigation flow.
    if namespace != 0 {
        return Err(OnlineArticleError::InvalidIdentity);
    }
    let revisions = page
        .get("revisions")
        .and_then(Value::as_array)
        .ok_or(OnlineArticleError::InvalidResponse)?;
    if revisions.len() != 1 {
        return Err(OnlineArticleError::InvalidResponse);
    }
    let revision_id = revisions[0]
        .get("revid")
        .and_then(Value::as_u64)
        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
        .ok_or(OnlineArticleError::InvalidIdentity)?;
    let timestamp = revisions[0]
        .get("timestamp")
        .and_then(Value::as_str)
        .filter(|t| valid_utc_timestamp(t))
        .ok_or(OnlineArticleError::InvalidIdentity)?;
    Ok(OnlineRevision {
        key,
        title: title.to_owned(),
        namespace,
        revision_id,
        timestamp: timestamp.to_owned(),
    })
}

/// Accept 'action=parse&oldid=<revision_id>&prop=text&formatversion=2'
/// only when its page, title, and revision agree with pinned query metadata.
/// Fail closed on missing IDs instead of treating renderer content as current.
/// Script/event-handler URLs are removed; the caller must still enforce a
/// restrictive WebView origin/link policy and verify every required visual.
pub fn parse_rendered_revision(
    body: &str,
    pinned: &OnlineRevision,
) -> Result<OnlineRenderedRevision, OnlineArticleError> {
    parse_rendered_revision_with_source(body, pinned).map(|(rendered, _)| rendered)
}

/// Like [`parse_rendered_revision`], also returning the identity-checked raw
/// `parse.text`. The raw HTML is untrusted: use it only as input to a reader
/// that emits plain text (`rendered_article`), never for display.
pub fn parse_rendered_revision_with_source(
    body: &str,
    pinned: &OnlineRevision,
) -> Result<(OnlineRenderedRevision, String), OnlineArticleError> {
    check_rendered_revision(body, pinned, false).map(|(rendered, raw, _)| (rendered, raw))
}

/// Whether a rendering reply says the revision no longer exists: the Action
/// API's `nosuchrevid`, which it gives for a revision of a page deleted (or
/// a revision hidden) since it was pinned. Any other reply, error or not, is
/// `false`; a public-dump build may leave such an article out (PACK-005).
pub fn reply_says_revision_is_gone(body: &str) -> bool {
    reply_error_code(body).as_deref() == Some("nosuchrevid")
}

/// Whether a rendering reply says the revision's text has been hidden: the
/// Action API's `permissiondenied`, which a reader without rights gets for a
/// revision whose text was deleted (revision deletion) after it was pinned,
/// while the page itself remains. Any other reply is `false` (PACK-005).
pub fn reply_says_revision_text_is_hidden(body: &str) -> bool {
    reply_error_code(body).as_deref() == Some("permissiondenied")
}

/// The `error.code` of a small, strictly parsed error reply.
fn reply_error_code(body: &str) -> Option<String> {
    if body.len() > MAX_GONE_REPLY_BYTES {
        return None;
    }
    let value: Value = crate::strict_json::parse(body).ok()?;
    value.get("error")?.get("code")?.as_str().map(str::to_owned)
}

/// An error reply is small; anything larger is not one.
const MAX_GONE_REPLY_BYTES: usize = 64 * 1024;

/// Like [`parse_rendered_revision_with_source`], for a revision pinned by a
/// public dump. A dump is weeks older than the renderer and pages are renamed
/// in between, so the reply may carry a newer (valid) title. Page and revision
/// IDs never change and must still match, as must the namespace. The returned
/// revision keeps the dump's title; the title the page has now is returned
/// when it differs.
pub fn parse_dump_rendered_revision_with_source(
    body: &str,
    pinned: &OnlineRevision,
) -> Result<(OnlineRenderedRevision, String, Option<String>), OnlineArticleError> {
    check_rendered_revision(body, pinned, true)
}

fn check_rendered_revision(
    body: &str,
    pinned: &OnlineRevision,
    renamed_ok: bool,
) -> Result<(OnlineRenderedRevision, String, Option<String>), OnlineArticleError> {
    pinned
        .key
        .validate()
        .map_err(|_| OnlineArticleError::InvalidIdentity)?;
    if pinned.key.page_id > i64::MAX as u64
        || pinned.revision_id == 0
        || pinned.revision_id > i64::MAX as u64
        || pinned.namespace != 0
        || !valid_title(&pinned.title)
        || !valid_utc_timestamp(&pinned.timestamp)
    {
        return Err(OnlineArticleError::InvalidIdentity);
    }
    let value = parse_response(body, MAX_RENDERED_BYTES)?;
    let parsed = value
        .get("parse")
        .ok_or(OnlineArticleError::InvalidResponse)?;
    let title = parsed.get("title").and_then(Value::as_str);
    if parsed.get("pageid").and_then(Value::as_u64) != Some(pinned.key.page_id)
        || parsed.get("revid").and_then(Value::as_u64) != Some(pinned.revision_id)
    {
        return Err(OnlineArticleError::RevisionMismatch);
    }
    // From here the page and revision IDs are the pinned ones, so a title or
    // namespace that does not fit is an identity failure, not a re-creation.
    let renamed = match title {
        Some(title) if title == pinned.title => None,
        Some(title) if renamed_ok && valid_title(title) => Some(title.to_owned()),
        _ => return Err(OnlineArticleError::IdentityMismatch),
    };
    // Some MediaWiki parse responses include an explicit namespace. Never
    // accept rendered content claiming a different namespace than the pinned
    // mainspace revision, even if page ID, title and revision match.
    if parsed
        .get("ns")
        .is_some_and(|ns| ns.as_i64() != Some(i64::from(pinned.namespace)))
    {
        return Err(OnlineArticleError::IdentityMismatch);
    }
    let raw_html = parsed
        .get("text")
        .and_then(Value::as_str)
        .filter(|html| !html.trim().is_empty())
        .ok_or(OnlineArticleError::InvalidResponse)?;
    let html = crate::reader_document::sanitize_online_article_html(raw_html);
    if html.trim().is_empty() {
        return Err(OnlineArticleError::UnsafeHtml);
    }
    Ok((
        OnlineRenderedRevision {
            revision: pinned.clone(),
            html,
        },
        raw_html.to_owned(),
        renamed,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn online_revision_and_render_reject_ambiguous_json_keys() {
        let valid_metadata = r#"{"query":{"pages":[{"pageid":42,"ns":0,"title":"Physics","revisions":[{"revid":333,"timestamp":"2026-10-13T10:45:00Z"}]}]}}"#;
        let pinned = parse_current_revision(valid_metadata, "enwiki", 42).unwrap();
        for body in [
            r#"{"query":{"pages":[{"pageid":42,"pageid":43,"ns":0,"title":"Physics","revisions":[{"revid":333,"timestamp":"2026-10-13T10:45:00Z"}]}]}}"#,
            r#"{"query":{"pages":[{"pageid":42,"ns":0,"title":"Physics","revisions":[{"revid":333,"r\u0065vid":334,"timestamp":"2026-10-13T10:45:00Z"}]}]}}"#,
            r#"{"query":{"pages":[{"pageid":42,"ns":0,"title":"Physics","revisions":[{"revid":333,"timestamp":"2026-10-13T10:45:00Z"}],"extra":{"a":1,"a":2}}]}}"#,
            r#"{"query":{"pages":[{"pageid":42,"ns":0,"title":"Physics","revisions":[{"revid":333,"timestamp":"2026-10-13T10:45:00Z"}]}]},"query":{"pages":[]}}"#,
        ] {
            assert_eq!(
                parse_current_revision(body, "enwiki", 42),
                Err(OnlineArticleError::InvalidResponse),
                "{body}"
            );
        }
        for body in [
            r#"{"parse":{"pageid":42,"pageid":43,"revid":333,"title":"Physics","text":"<p>Physics</p>"}}"#,
            r#"{"parse":{"pageid":42,"revid":333,"r\u0065vid":334,"title":"Physics","text":"<p>Physics</p>"}}"#,
            r#"{"parse":{"pageid":42,"revid":333,"title":"Physics","text":"<p>Physics</p>","text":"<p>Other</p>"}}"#,
            r#"{"parse":{"pageid":42,"revid":333,"title":"Physics","text":"<p>Physics</p>","extra":{"x":1,"x":2}}}"#,
        ] {
            assert_eq!(
                parse_rendered_revision(body, &pinned),
                Err(OnlineArticleError::InvalidResponse),
                "{body}"
            );
        }
        assert!(parse_rendered_revision(
            r#"{"parse":{"pageid":42,"revid":333,"title":"Physics","text":"<p>Physics</p>"}}"#,
            &pinned
        )
        .is_ok());
    }

    const META: &str = r#"{"query":{"pages":[{"pageid":42,"ns":0,"title":"Énergie","revisions":[{"revid":300,"timestamp":"2026-10-13T10:45:00Z"}]}]}}"#;
    const RENDER: &str = r#"{"parse":{"title":"Énergie","pageid":42,"revid":300,"text":"<p onclick=\"bad()\">Hello</p><script>bad()</script><a href=\"javascript:bad()\">bad link</a>"}}"#;

    #[test]
    fn rejects_directional_marks_in_revision_navigation_titles() {
        for escaped in ["\\u061c", "\\u200e", "\\u200f", "\\u202e", "\\u2066"] {
            let response = META.replace("Énergie", &format!("Énergie{escaped}"));
            assert_eq!(
                parse_current_revision(&response, "frwiki", 42),
                Err(OnlineArticleError::InvalidIdentity)
            );
        }
        let mut pinned = parse_current_revision(META, "frwiki", 42).unwrap();
        pinned.title.push('\u{200e}');
        assert_eq!(
            parse_rendered_revision(RENDER, &pinned),
            Err(OnlineArticleError::InvalidIdentity)
        );
    }

    #[test]
    fn revision_parser_rejects_invisible_and_noncharacter_titles() {
        for marker in [
            '\u{200b}',
            '\u{2028}',
            '\u{2060}',
            '\u{206a}',
            '\u{fdd0}',
            '\u{ffff}',
            '\u{10ffff}',
        ] {
            let response = META.replace("Énergie", &format!("Énergie{marker}"));
            assert_eq!(
                parse_current_revision(&response, "frwiki", 42),
                Err(OnlineArticleError::InvalidIdentity)
            );
        }
    }

    #[test]
    fn rejects_explicitly_incomplete_revision_responses() {
        let incomplete = META.replacen(r#"{"query":"#, r#"{"batchcomplete":false,"query":"#, 1);
        assert_eq!(
            parse_current_revision(&incomplete, "frwiki", 42),
            Err(OnlineArticleError::InvalidResponse)
        );
        let revision = parse_current_revision(META, "frwiki", 42).unwrap();
        let incomplete = RENDER.replacen(r#"{"parse":"#, r#"{"batchcomplete":false,"parse":"#, 1);
        assert_eq!(
            parse_rendered_revision(&incomplete, &revision),
            Err(OnlineArticleError::InvalidResponse)
        );
    }

    #[test]
    fn revision_timestamp_rejects_impossible_calendar_dates() {
        for bad in [
            "0000-01-01T00:00:00Z",
            "2026-02-29T10:45:00Z",
            "2026-04-31T10:45:00Z",
            "1900-02-29T10:45:00Z",
            "2026-00-01T10:45:00Z",
            "2026-01-00T10:45:00Z",
            "2026-01-01T24:00:00Z",
        ] {
            let payload = META.replace("2026-10-13T10:45:00Z", bad);
            assert_eq!(
                parse_current_revision(&payload, "frwiki", 42),
                Err(OnlineArticleError::InvalidIdentity),
                "{bad}"
            );
        }
        for valid in [
            "2024-02-29T23:59:59Z",
            "2000-02-29T00:00:00Z",
            "2026-04-30T10:45:00Z",
        ] {
            let payload = META.replace("2026-10-13T10:45:00Z", valid);
            assert!(
                parse_current_revision(&payload, "frwiki", 42).is_ok(),
                "{valid}"
            );
        }
    }

    #[test]
    fn exact_revision_join_sanitizes_untrusted_html() {
        let revision = parse_current_revision(META, "frwiki", 42).unwrap();
        assert_eq!(revision.key.page_id, 42);
        assert_eq!(revision.title, "Énergie");
        assert_eq!(revision.revision_id, 300);
        let article = parse_rendered_revision(RENDER, &revision).unwrap();
        assert!(article.html.contains("Hello"));
        for forbidden in ["<script", "onclick", "javascript:", "bad()"] {
            assert!(!article.html.contains(forbidden), "{forbidden}");
        }
        assert_eq!(article.revision, revision);
    }

    #[test]
    fn rejects_mismatched_identity_and_stale_html() {
        let revision = parse_current_revision(META, "frwiki", 42).unwrap();
        assert_eq!(
            parse_current_revision(META, "frwiki", 43),
            Err(OnlineArticleError::InvalidIdentity)
        );
        for bad in [
            RENDER.replace(r#""revid":300"#, r#""revid":301"#),
            RENDER.replace(r#""pageid":42"#, r#""pageid":43"#),
            RENDER.replace(r#","revid":300"#, ""),
        ] {
            assert_eq!(
                parse_rendered_revision(&bad, &revision),
                Err(OnlineArticleError::RevisionMismatch)
            );
        }
        // The pinned IDs under another title: an identity failure (owner
        // decision 10), not a re-creation.
        assert_eq!(
            parse_rendered_revision(&RENDER.replace("Énergie", "Another"), &revision),
            Err(OnlineArticleError::IdentityMismatch)
        );
    }

    #[test]
    fn page_id_metadata_rejects_all_title_resolution_markers() {
        for (field, marker) in [
            ("redirects", serde_json::json!([])),
            ("normalized", serde_json::json!([])),
            (
                "normalized",
                serde_json::json!([{"from": "Énergie", "to": "Energy"}]),
            ),
            ("interwiki", serde_json::json!([])),
            (
                "interwiki",
                serde_json::json!([{"title": "Énergie", "url": "https://en.wikipedia.org/wiki/Energy"}]),
            ),
        ] {
            let mut response: Value = serde_json::from_str(META).unwrap();
            response["query"][field] = marker;
            assert_eq!(
                parse_current_revision(&response.to_string(), "frwiki", 42),
                Err(OnlineArticleError::RedirectNeedsResolution),
                "{field}"
            );
        }
        assert_eq!(
            parse_current_revision(META, "frwiki", 42)
                .unwrap()
                .revision_id,
            300
        );
    }

    #[test]
    fn query_level_redirects_require_explicit_resolution() {
        let response = META.replacen(
            r#"{"query":{"pages":"#,
            r#"{"query":{"redirects":[{"from":"Alias","to":"Énergie"}],"pages":"#,
            1,
        );
        assert_eq!(
            parse_current_revision(&response, "frwiki", 42),
            Err(OnlineArticleError::RedirectNeedsResolution)
        );
    }

    #[test]
    fn rejects_missing_redirect_multiple_revisions_and_noncanonical_metadata() {
        for (body, expected) in [
            (
                META.replace(r#""pageid":42"#, r#""pageid":0"#),
                OnlineArticleError::InvalidIdentity,
            ),
            (
                META.replace(r#""ns":0"#, r#""ns":1"#),
                OnlineArticleError::InvalidIdentity,
            ),
            (
                META.replace(r#""ns":0"#, r#""ns":2147483648"#),
                OnlineArticleError::InvalidIdentity,
            ),
            (
                META.replace(r#""revid":300"#, r#""revid":0"#),
                OnlineArticleError::InvalidIdentity,
            ),
            (
                META.replace("2026-10-13T10:45:00Z", "not-a-date"),
                OnlineArticleError::InvalidIdentity,
            ),
            (
                META.replace(r#""title":"Énergie""#, r#""title":"Bad\nTitle""#),
                OnlineArticleError::InvalidIdentity,
            ),
            (
                META.replace(
                    r#""revisions":[{"revid":300,"timestamp":"2026-10-13T10:45:00Z"}]"#,
                    r#""revisions":[]"#,
                ),
                OnlineArticleError::InvalidResponse,
            ),
            (
                META.replace(r#""pageid":42"#, r#""missing":true,"pageid":42"#),
                OnlineArticleError::MissingPage,
            ),
            (
                META.replace(r#""pageid":42"#, r#""redirect":true,"pageid":42"#),
                OnlineArticleError::RedirectNeedsResolution,
            ),
        ] {
            assert_eq!(parse_current_revision(&body, "frwiki", 42), Err(expected));
        }
        assert_eq!(
            parse_current_revision(r#"{"error":{"code":"readonly"}}"#, "frwiki", 42),
            Err(OnlineArticleError::ApiError)
        );
        assert_eq!(
            parse_current_revision(&" ".repeat(MAX_METADATA_BYTES + 1), "frwiki", 42),
            Err(OnlineArticleError::ResponseTooLarge)
        );
        assert_eq!(
            parse_current_revision(r#"{"query":{"pages":[]}}"#, "frwiki", 42),
            Err(OnlineArticleError::InvalidResponse)
        );
    }

    #[test]
    fn only_a_permissiondenied_reply_says_a_pinned_revision_text_is_hidden() {
        // enwiki, 2026-12-06: *Lottery ticket hypothesis* (page 77166040)
        // still exists, but the text of revision 1383018192, which the dump
        // of 2026-11-01 pins, has since been deleted.
        let hidden = r#"{"error":{"code":"permissiondenied","info":"You don't have permission to view deleted text or changes between deleted revisions.","docref":"See https://en.wikipedia.org/w/api.php for API usage."},"servedby":"mw-api-ext.codfw.migration"}"#;
        assert!(reply_says_revision_text_is_hidden(hidden));
        assert!(!reply_says_revision_is_gone(hidden));
        for other in [
            r#"{"error":{"code":"nosuchrevid","info":"There is no revision with ID 1."}}"#,
            r#"{"error":{"code":"ratelimited","info":"permissiondenied"}}"#,
            r#"{"error":{"info":"permissiondenied"}}"#,
            r#"{"error":"permissiondenied"}"#,
            r#"{"error":{"code":"permissiondenied"},"error":{"code":"x"}}"#,
            r#"{"parse":{"title":"X","pageid":1,"revid":2,"text":"<p>x</p>"}}"#,
            "permissiondenied",
            "",
        ] {
            assert!(!reply_says_revision_text_is_hidden(other), "{other}");
        }
        let padded = format!("{}{}", hidden, " ".repeat(64 * 1024));
        assert!(
            !reply_says_revision_text_is_hidden(&padded),
            "too large for an error"
        );
    }

    #[test]
    fn only_a_nosuchrevid_reply_says_a_pinned_revision_is_gone() {
        // enwiki, 2026-12-06: *Society for Quantitative Analysis of
        // Behavior* (page 12846728) was deleted on 2026-11-28; the dump of
        // 2026-11-01 pins revision 1371091066.
        let gone = r#"{"error":{"code":"nosuchrevid","info":"There is no revision with ID 1371091066.","docref":"See https://en.wikipedia.org/w/api.php for API usage."},"servedby":"mw-api-ext.codfw.main"}"#;
        assert!(reply_says_revision_is_gone(gone));
        for other in [
            r#"{"error":{"code":"ratelimited","info":"slow down"}}"#,
            r#"{"error":{"code":"internal_api_error_DBQueryError","info":"x"}}"#,
            r#"{"error":{"info":"nosuchrevid"}}"#,
            r#"{"error":"nosuchrevid"}"#,
            r#"{"parse":{"title":"X","pageid":1,"revid":2,"text":"<p>x</p>"}}"#,
            r#"{"error":{"code":"nosuchrevid"},"error":{"code":"x"}}"#,
            "nosuchrevid",
            "",
        ] {
            assert!(!reply_says_revision_is_gone(other), "{other}");
        }
        let padded = format!("{}{}", gone, " ".repeat(64 * 1024));
        assert!(
            !reply_says_revision_is_gone(&padded),
            "too large for an error"
        );
    }

    #[test]
    fn a_dump_revision_may_be_rendered_under_a_newer_title_and_nothing_else() {
        let revision = parse_current_revision(META, "frwiki", 42).unwrap();
        let renamed = RENDER.replace("Énergie", "Énergie (physique)");
        // The online reader stays strict.
        assert_eq!(
            parse_rendered_revision(&renamed, &revision),
            Err(OnlineArticleError::IdentityMismatch)
        );
        let (rendered, _, now) =
            parse_dump_rendered_revision_with_source(&renamed, &revision).unwrap();
        assert_eq!(rendered.revision, revision, "keeps the dump's title");
        assert_eq!(now.as_deref(), Some("Énergie (physique)"));
        let (_, _, now) = parse_dump_rendered_revision_with_source(RENDER, &revision).unwrap();
        assert_eq!(now, None);
        // Another page or revision is a re-creation (owner decision 10:
        // omitted with a notice).
        for bad in [
            renamed.replace(r#""revid":300"#, r#""revid":301"#),
            renamed.replace(r#""pageid":42"#, r#""pageid":43"#),
        ] {
            assert_eq!(
                parse_dump_rendered_revision_with_source(&bad, &revision).map(|_| ()),
                Err(OnlineArticleError::RevisionMismatch),
                "{bad}"
            );
        }
        // The same page and revision with another namespace, or a title that
        // is empty, forbidden or absent, is an identity failure.
        for bad in [
            RENDER.replace(
                r#""title":"Énergie""#,
                r#""ns":1,"title":"Énergie (physique)""#,
            ),
            RENDER.replace("Énergie", ""),
            RENDER.replace("Énergie", "Bad\u{202e}title"),
            RENDER.replace(r#""title":"Énergie","#, ""),
        ] {
            assert_eq!(
                parse_dump_rendered_revision_with_source(&bad, &revision).map(|_| ()),
                Err(OnlineArticleError::IdentityMismatch),
                "{bad}"
            );
        }
    }

    #[test]
    fn rendered_namespace_cannot_disagree_with_pinned_revision() {
        let revision = parse_current_revision(META, "frwiki", 42).unwrap();
        let valid = RENDER.replace(r#""title":"Énergie""#, r#""ns":0,"title":"Énergie""#);
        assert!(parse_rendered_revision(&valid, &revision).is_ok());
        for ns in ["1", "-1", r#""0""#, "null"] {
            let forged = RENDER.replace(
                r#""title":"Énergie""#,
                &format!(r#""ns":{ns},"title":"Énergie""#),
            );
            assert_eq!(
                parse_rendered_revision(&forged, &revision),
                Err(OnlineArticleError::IdentityMismatch),
                "{ns}"
            );
        }
    }

    #[test]
    fn malformed_rendering_and_unpinned_output_fail_closed() {
        let revision = parse_current_revision(META, "frwiki", 42).unwrap();
        let mut forged_namespace = revision.clone();
        forged_namespace.namespace = 1;
        assert_eq!(
            parse_rendered_revision(RENDER, &forged_namespace),
            Err(OnlineArticleError::InvalidIdentity)
        );
        assert_eq!(
            parse_rendered_revision(
                r#"{"parse":{"pageid":42,"revid":300,"title":"Énergie","text":"<script>bad()</script>"}}"#,
                &revision
            ),
            Err(OnlineArticleError::UnsafeHtml)
        );
        assert_eq!(
            parse_rendered_revision(r#"{"error":{"code":"permissiondenied"}}"#, &revision),
            Err(OnlineArticleError::ApiError)
        );
        assert_eq!(
            parse_rendered_revision(
                r#"{"parse":{"pageid":42,"title":"Énergie","text":"<p>hello</p>"}}"#,
                &revision
            ),
            Err(OnlineArticleError::RevisionMismatch)
        );
    }
}
