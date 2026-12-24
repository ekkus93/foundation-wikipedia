//! REM-022.4: article packs whose title tables hold redirect names.

use super::*;

/// The named article is short; the other mentions the redirect name often,
/// so only the title order can put the named one first.
fn pack(version: u64, names: Vec<&'static str>) -> Vec<u8> {
    let mut pack = ArticlePack::new(
        "enwiki/biology/01",
        vec![
            (article(7, "DNA", 100, "A molecule."), names),
            (
                article(
                    8,
                    "Gene",
                    100,
                    "Deoxyribonucleic acid, deoxyribonucleic acid, deoxyribonucleic acid.",
                ),
                vec![],
            ),
        ],
    );
    pack.version = version;
    pack.origin = official();
    pack.bytes()
}

fn page(library: &Library, title: &str) -> Option<u64> {
    library
        .lookup_title("enwiki", title)
        .unwrap()
        .map(|key| key.page_id)
}

fn first_hit(library: &Library, query: &str) -> Option<String> {
    library
        .search_bounded(query, 10, TermMatch::All)
        .unwrap()
        .into_iter()
        .next()
        .map(|(hit, _)| hit.title)
}

#[test]
fn a_redirect_name_resolves_opens_and_is_found_first() {
    let library = open(&temp_root("redirect-names"));
    install(&library, &pack(1, vec!["Deoxyribonucleic acid"])).unwrap();
    assert_eq!(page(&library, "Deoxyribonucleic acid"), Some(7));
    // As a link writes it.
    assert_eq!(page(&library, "deoxyribonucleic_acid"), Some(7));
    assert_eq!(library.article("enwiki", 7).unwrap().unwrap().title, "DNA");
    for query in ["Deoxyribonucleic acid", "deoxyribonucleic acid"] {
        assert_eq!(
            first_hit(&library, query).as_deref(),
            Some("DNA"),
            "{query}"
        );
    }
}

#[test]
fn an_update_that_adds_redirect_names_retires_the_old_pack() {
    let library = open(&temp_root("redirect-update"));
    install(&library, &pack(1, vec![])).unwrap();
    assert_eq!(page(&library, "Deoxyribonucleic acid"), None);
    install(&library, &pack(2, vec!["Deoxyribonucleic acid"])).unwrap();
    let packs = library.packs().unwrap();
    assert_eq!(packs.iter().map(|p| p.version).collect::<Vec<_>>(), [2]);
    assert_eq!(page(&library, "Deoxyribonucleic acid"), Some(7));
    assert_eq!(
        first_hit(&library, "Deoxyribonucleic acid").as_deref(),
        Some("DNA")
    );
    assert_eq!(
        library
            .search("molecule", 10, TermMatch::All)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_redirect_name_held_by_two_packs_resolves_the_same_in_any_order() {
    let one = ArticlePack::new(
        "enwiki/biology/01",
        vec![(article(7, "DNA", 100, "A molecule."), vec!["Code"])],
    )
    .bytes();
    let two = ArticlePack::new(
        "enwiki/cs/01",
        vec![(article(9, "Source code", 100, "A program."), vec!["Code"])],
    )
    .bytes();
    let pages: Vec<Option<u64>> = [[&one, &two], [&two, &one]]
        .into_iter()
        .map(|order| {
            let library = open(&temp_root("redirect-clash"));
            for bytes in order {
                install(&library, bytes).unwrap();
            }
            page(&library, "Code")
        })
        .collect();
    assert!(pages[0].is_some());
    assert_eq!(pages[0], pages[1]);
}
