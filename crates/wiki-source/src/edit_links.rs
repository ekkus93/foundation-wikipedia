//! REM-002.5: Wikipedia's editing affordances (Wikidata edit pencils, `[edit]`
//! section links, "Edit links" for other languages) do nothing offline, and
//! their icons are images a pack does not hold. They are removed as whole
//! elements from sanitised article HTML, by the sanitisers shared by the pack
//! builder and both readers, so packs already installed are fixed on display.
//!
//! Runs on the output of the sanitiser, which is normalised: lower-case tags,
//! double-quoted attributes, no comments, `<` only ever starting a tag.

/// Classes whose whole element is an editing affordance.
const EDIT_CLASSES: [&str; 5] = [
    // The Wikidata pencil beside an infobox value.
    "penicon",
    "wikidata-link",
    // The "[edit]" link of a section heading.
    "mw-editsection",
    "mw-editsection-like",
    // "Edit links" under the other-language list.
    "wb-langlinks-edit",
];

const VOID: [&str; 14] = [
    "img", "br", "hr", "meta", "link", "wbr", "input", "source", "track", "area", "col", "embed",
    "base", "param",
];

fn tag_end(html: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    for (offset, c) in html[start..].char_indices() {
        match (quote, c) {
            (None, '"') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(start + offset + 1),
            _ => {}
        }
    }
    None
}

fn name_of(tag: &str) -> (bool, &str) {
    let inner = tag.trim_start_matches('<');
    let (closing, inner) = match inner.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, inner),
    };
    let end = inner
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(inner.len());
    (closing, &inner[..end])
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!(" {name}=\"");
    let start = tag.find(&needle)? + needle.len();
    Some(&tag[start..start + tag[start..].find('"')?])
}

fn is_edit_affordance(tag: &str) -> bool {
    let by_class = attribute(tag, "class").is_some_and(|classes| {
        classes
            .split_ascii_whitespace()
            .any(|class| EDIT_CLASSES.contains(&class))
    });
    // A bare link to edit the item, with or without its wrapper.
    let (_, name) = name_of(tag);
    by_class
        || (name == "a"
            && attribute(tag, "title")
                .is_some_and(|title| title.starts_with("Edit this at Wikidata")))
}

/// End of the element whose start tag ends at `open_end`, or `None` when it
/// is never closed (then nothing is removed).
fn element_end(html: &str, name: &str, open_end: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut at = open_end;
    while let Some(found) = html[at..].find('<') {
        let start = at + found;
        let end = tag_end(html, start)?;
        let tag = &html[start..end];
        let (closing, tag_name) = name_of(tag);
        if tag_name == name {
            if closing {
                depth -= 1;
                if depth == 0 {
                    return Some(end);
                }
            } else if !tag.ends_with("/>") {
                depth += 1;
            }
        }
        at = end;
    }
    None
}

/// `html` without its editing affordances.
pub(crate) fn without_edit_affordances(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    let mut scan = 0;
    while let Some(found) = html[scan..].find('<') {
        let start = scan + found;
        let Some(end) = tag_end(html, start) else {
            break;
        };
        let tag = &html[start..end];
        let (closing, name) = name_of(tag);
        scan = end;
        if closing || name.is_empty() || !is_edit_affordance(tag) {
            continue;
        }
        let stop = if VOID.contains(&name) || tag.ends_with("/>") {
            end
        } else {
            match element_end(html, name, end) {
                Some(stop) => stop,
                None => continue,
            }
        };
        out.push_str(&html[at..start]);
        at = stop;
        scan = stop;
    }
    out.push_str(&html[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PENCIL: &str = concat!(
        "<span class=\"penicon autoconfirmed-show\">&nbsp;<span class=\"mw-valign-text-top\" typeof=\"mw:File\">",
        "<a href=\"https://www.wikidata.org/wiki/Q1#P348\" title=\"Edit this at Wikidata\">",
        "<img alt=\"Edit this at Wikidata\" src=\"https://upload.wikimedia.org/wikipedia/en/thumb/8/8a/OOjs_UI_icon_edit-ltr-progressive.svg/10px-OOjs_UI_icon_edit-ltr-progressive.svg.png\">",
        "</a></span></span>"
    );

    #[test]
    fn the_wikidata_pencil_goes_with_its_icon_and_the_value_stays() {
        let html = format!("<td>1.2.3 {PENCIL}</td><td><img src=\"x\" alt=\"Logo\"></td>");
        assert_eq!(
            without_edit_affordances(&html),
            "<td>1.2.3 </td><td><img src=\"x\" alt=\"Logo\"></td>"
        );
    }

    #[test]
    fn section_edit_links_and_edit_links_go_nested_spans_included() {
        let html = concat!(
            "<h2>History<span class=\"mw-editsection\"><span class=\"mw-editsection-bracket\">[</span>",
            "<a href=\"/w/index.php?action=edit\">edit</a><span>]</span></span></h2><p>Text</p>",
            "<span class=\"wb-langlinks-edit wb-langlinks-link\"><a href=\"https://www.wikidata.org/x\">Edit links</a></span>",
            "<p>End</p>"
        );
        assert_eq!(
            without_edit_affordances(html),
            "<h2>History</h2><p>Text</p><p>End</p>"
        );
    }

    #[test]
    fn a_bare_edit_link_is_removed_and_ordinary_links_and_images_stay() {
        let html = concat!(
            "<a href=\"https://www.wikidata.org/wiki/Q1\" title=\"Edit this at Wikidata\"><img src=\"p\"></a>",
            "<a href=\"https://www.wikidata.org/wiki/Q1\" title=\"Wikidata item\">item</a>",
            "<span class=\"noprint\">kept</span><span class=\"penicons\">kept</span>"
        );
        assert_eq!(
            without_edit_affordances(html),
            concat!(
                "<a href=\"https://www.wikidata.org/wiki/Q1\" title=\"Wikidata item\">item</a>",
                "<span class=\"noprint\">kept</span><span class=\"penicons\">kept</span>"
            )
        );
    }

    #[test]
    fn an_unclosed_affordance_removes_nothing() {
        let html = "<p>a</p><span class=\"mw-editsection\"><b>x</b>";
        assert_eq!(without_edit_affordances(html), html);
    }
}
