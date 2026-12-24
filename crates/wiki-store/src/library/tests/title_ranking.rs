//! REM-022.1/.2: at full-library scale a search that names an article must
//! return it first. The failure needs more title matches than the result
//! limit and a main article much longer than the rest.

use super::*;

const LIMIT: usize = 10;

/// An article whose body is `words` filler words and then `text`.
fn long(page_id: u64, title: &str, text: &str, words: usize) -> Article {
    let mut body = String::new();
    for n in 0..words {
        body.push_str(&format!("filler{n} "));
    }
    body.push_str(text);
    article(page_id, title, 1, &body)
}

/// Many short articles titled `pattern` with `{}` replaced by a number.
fn many(
    first_page: u64,
    count: u64,
    pattern: &str,
    text: &str,
) -> Vec<(Article, Vec<&'static str>)> {
    (0..count)
        .map(|n| {
            let title = pattern.replace("{}", &n.to_string());
            (article(first_page + n, &title, 1, text), vec![])
        })
        .collect()
}

fn library_of(name: &str, articles: Vec<(Article, Vec<&'static str>)>) -> (PathBuf, Library) {
    let root = temp_root(name);
    let library = open(&root);
    install(
        &library,
        &ArticlePack::new("enwiki/titles/01", articles).bytes(),
    )
    .unwrap();
    (root, library)
}

fn found(library: &Library, query: &str, limit: usize) -> Vec<String> {
    let titles = bounded_titles(library, query, limit, TermMatch::All);
    assert!(titles.len() <= limit, "{titles:?}");
    let distinct: std::collections::BTreeSet<_> = titles.iter().collect();
    assert_eq!(distinct.len(), titles.len(), "repeated: {titles:?}");
    titles
}

#[test]
fn the_article_named_by_the_query_comes_first_however_long_it_is() {
    let mut articles = many(1_000, 300, "Water accord {}", "water water water");
    articles.extend(many(2_000, 100, "Heavy water {}", "water water water"));
    articles.push((long(1, "Water", "water", 3_000), vec!["Aqua"]));
    articles.push((long(2, "Water (classical element)", "water", 3_000), vec![]));
    let (root, library) = library_of("title-water", articles);

    for query in ["Water", "water", "WATER", "  water "] {
        let titles = found(&library, query, LIMIT);
        assert_eq!(titles[0], "Water", "{query:?}: {titles:?}");
        assert_eq!(titles[1], "Water (classical element)", "{titles:?}");
        assert_eq!(titles.len(), LIMIT);
        // Titles that begin with the query come before incidental matches.
        assert!(
            titles.iter().all(|title| title.starts_with("Water")),
            "{titles:?}"
        );
    }
    assert_eq!(found(&library, "water", 1), ["Water"]);
    // A redirect names its article too.
    assert_eq!(found(&library, "aqua", LIMIT)[0], "Water");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn titles_beginning_with_the_query_come_before_shorter_incidental_ones() {
    let mut articles = many(1_000, 300, "Heavy water {}", "water water water");
    articles.extend(many(2_000, 3, "Water under the bridge {}", "water"));
    articles.push((long(1, "Water", "water", 3_000), vec![]));
    let (root, library) = library_of("title-prefix", articles);

    let titles = found(&library, "water", LIMIT);
    assert_eq!(
        titles[..4],
        [
            "Water",
            "Water under the bridge 0",
            "Water under the bridge 1",
            "Water under the bridge 2",
        ],
        "{titles:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_disambiguated_title_is_found_by_its_base_before_incidental_titles() {
    let mut articles = many(1_000, 300, "Stem cell {}", "cell cell cell");
    articles.push((long(1, "Cell (biology)", "cell", 3_000), vec![]));
    articles.push((article(2, "Cell (processor)", 1, "cell chip"), vec![]));
    articles.push((article(3, "Chief cell", 1, "cell cell cell cell"), vec![]));
    let (root, library) = library_of("title-cell", articles);

    let titles = found(&library, "cell", LIMIT);
    assert_eq!(
        titles[..2],
        ["Cell (biology)", "Cell (processor)"],
        "{titles:?}"
    );
    // Named in full, in either order of words.
    for query in ["cell biology", "Cell (biology)", "cell_(biology)"] {
        assert_eq!(
            found(&library, query, LIMIT)[0],
            "Cell (biology)",
            "{query}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_query_of_several_words_a_case_or_an_accent_still_names_its_article() {
    let mut articles = many(1_000, 100, "Speed of light test {}", "speed of light");
    articles.extend(many(2_000, 100, "DNA repair {}", "dna dna dna"));
    articles.extend(many(3_000, 100, "Électricité statique {}", "électricité"));
    articles.push((long(1, "Speed of light", "speed of light", 3_000), vec![]));
    articles.push((long(2, "DNA", "dna", 3_000), vec![]));
    articles.push((long(3, "Électricité", "électricité", 3_000), vec![]));
    let (root, library) = library_of("title-forms", articles);

    for (query, title) in [
        ("speed of light", "Speed of light"),
        ("Speed_of_Light", "Speed of light"),
        ("light speed", "Speed of light"),
        ("dna", "DNA"),
        ("Dna", "DNA"),
        ("électricité", "Électricité"),
        ("electricite", "Électricité"),
    ] {
        let titles = found(&library, query, LIMIT);
        assert_eq!(titles[0], title, "{query:?}: {titles:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_query_that_names_no_article_lists_title_matches_then_body_matches() {
    let mut articles = many(1_000, 30, "Water accord {}", "a treaty");
    articles.push((
        article(1, "Treaty", 1, "The water accord was signed."),
        vec![],
    ));
    let (root, library) = library_of("title-none", articles);

    let titles = found(&library, "accord water", 40);
    assert_eq!(titles.len(), 31, "{titles:?}");
    assert_eq!(titles[30], "Treaty", "{titles:?}");
    assert!(found(&library, "zzzz", LIMIT).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn one_result_per_page_from_the_winning_copy_and_none_from_a_pack_not_ready() {
    let root = temp_root("title-copies");
    let library = open(&root);
    let older = ArticlePack::new(
        "enwiki/older/01",
        vec![(article(1, "Water", 100, "Old water."), vec![])],
    );
    let newer = ArticlePack::new(
        "enwiki/newer/01",
        vec![(article(1, "Water", 150, "New water."), vec![])],
    );
    let other = ArticlePack::new(
        "enwiki/other/01",
        vec![(
            article(2, "Water (element)", 1, "An element."),
            vec!["Aqua"],
        )],
    );
    install(&library, &older.bytes()).unwrap();
    install(&library, &newer.bytes()).unwrap();
    let other = install(&library, &other.bytes()).unwrap();

    let hits = library
        .search_bounded("water", LIMIT, TermMatch::All)
        .unwrap();
    let pages: Vec<_> = hits
        .iter()
        .map(|(hit, _)| (hit.key.page_id, hit.revision_id))
        .collect();
    assert_eq!(pages, [(1, 150), (2, 1)]);

    super::super::lock(&library.conn)
        .execute(
            "UPDATE packs SET state='damaged' WHERE digest=?1",
            [&other.digest],
        )
        .unwrap();
    assert_eq!(found(&library, "water", LIMIT), ["Water"]);
    for query in ["water element", "aqua"] {
        assert!(found(&library, query, LIMIT).is_empty(), "{query}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Every statement the title stage adds is an index search (or the full-text
/// match itself); only `packs`, one row per installed pack, is scanned.
#[test]
fn every_title_statement_searches_an_index() {
    use super::super::title_search::*;
    let (root, library) = library_of("title-plans", many(1, 5, "Water {}", "water"));
    let conn = super::super::lock(&library.conn);
    for (name, sql, scanned) in [
        ("projects", PROJECTS_SQL, Some("packs")),
        ("exact title", TITLE_KEY_SQL, None),
        ("title prefix", TITLE_RANGE_SQL, None),
        ("page copy", PAGE_SQL, None),
        ("title matches", TITLE_ENTRIES_SQL, Some("article_fts")),
        ("entry article", ENTRY_SQL, None),
    ] {
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let unbound = vec![rusqlite::types::Value::Null; stmt.parameter_count()];
        let steps: Vec<String> = stmt
            .query_map(rusqlite::params_from_iter(unbound), |row| row.get(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        println!("{name}: {}", steps.join(" | "));
        for step in steps.iter().filter(|step| step.starts_with("SCAN ")) {
            let table = step.split(' ').nth(1).unwrap();
            assert_eq!(Some(table), scanned, "{name}: {steps:?}");
        }
    }
    drop(conn);
    let _ = std::fs::remove_dir_all(&root);
}

/// REM-021.5: the title statements reach an index kept in its own file.
#[test]
fn titles_are_ordered_the_same_with_the_index_in_its_own_file() {
    let root = temp_root("title-split");
    let library =
        Library::open_with_search_dir(&root.join("library"), &keyring(), &root.join("search"))
            .unwrap();
    let mut articles = many(1_000, 30, "Water accord {}", "water water water");
    articles.push((long(1, "Water", "water", 3_000), vec![]));
    install(
        &library,
        &ArticlePack::new("enwiki/titles/01", articles).bytes(),
    )
    .unwrap();
    assert_eq!(found(&library, "water", LIMIT)[0], "Water");
    let _ = std::fs::remove_dir_all(&root);
}

/// Found on the full science library (233,145 articles): "Group theory",
/// "Theory of relativity" and "Cell division" were not among the 20 results
/// for "group", "theory" and "cell", while titles early in the alphabet were.
#[test]
#[ignore = "REM-022: the prefix scan stops at the first `limit` titles in byte order (docs/REM_022_3)"]
fn titles_beginning_with_the_query_are_chosen_by_the_order_not_the_alphabet() {
    let mut articles = many(1_000, 30, "Water accord {}", "water");
    // Ten or more titles with as few words and longer bodies fill the title
    // matches' share of the limit.
    articles.extend((0..30).map(|n| {
        (
            long(2_000 + n, &format!("Heavy{n} water"), "water", 600),
            vec![],
        )
    }));
    articles.push((long(1, "Water", "water", 3_000), vec![]));
    articles.push((long(2, "Water cycle", "water", 300), vec![]));
    let (root, library) = library_of("title-prefix-alphabet", articles);

    let titles = found(&library, "water", LIMIT);
    assert_eq!(titles[..2], ["Water", "Water cycle"], "{titles:?}");
    // A longer list begins with the shorter one.
    assert_eq!(found(&library, "water", 100)[..LIMIT], titles[..]);
    let _ = std::fs::remove_dir_all(&root);
}

/// Found on the full science library: "graph" gave "Graph (topology)" before
/// "Graph (discrete mathematics)", and "vector" the biology article before
/// the mathematics one, because the disambiguation has fewer words.
#[test]
#[ignore = "REM-022: open ranking choice, a shorter disambiguation beats the longer article (docs/REM_022_3)"]
fn the_longer_of_two_disambiguated_articles_comes_first() {
    let articles = vec![
        (article(1, "Graph (topology)", 1, "graph"), vec![]),
        (
            long(2, "Graph (discrete mathematics)", "graph", 3_000),
            vec![],
        ),
    ];
    let (root, library) = library_of("title-disambiguated", articles);

    let titles = found(&library, "graph", LIMIT);
    assert_eq!(titles[0], "Graph (discrete mathematics)", "{titles:?}");
    let _ = std::fs::remove_dir_all(&root);
}
