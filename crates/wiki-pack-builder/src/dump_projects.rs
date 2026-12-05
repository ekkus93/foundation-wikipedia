//! Articles a WikiProject has tagged, from the public dump's tables.
//!
//! English Wikipedia's subject projects (WikiProject Mathematics, Physics, …)
//! put a banner on an article's **talk page**. The banner files the talk page
//! in a quality-class tracking category such as
//! `Category:Start-Class mathematics articles`. So a subject's articles are
//! the subject pages of the talk pages in its `<Class>-Class <subject>
//! articles` categories.
//!
//! This is the editors' own subject assignment, and it reaches articles the
//! category tree misses. It reads `linktarget`, `categorylinks`, `page`
//! (twice, three times when an article has moved) and `redirect`, with memory
//! bounded by the tagged pages.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::dump_categories::{
    field, read, title_key, DumpCategoryTables, DumpTopicError, TopicProgress, CATEGORYLINKS,
    LINKTARGET, PAGE, REDIRECT,
};
use crate::dump_sql::SqlDumpError;

const NS_ARTICLE: i64 = 0;
const NS_TALK: i64 = 1;
const NS_CATEGORY: i64 = 14;

/// Most tagged talk pages kept across all subjects.
const MAX_TAGGED: usize = 3_000_000;
/// Most subjects in one call.
pub const MAX_SUBJECTS: usize = 64;

/// The quality classes that are articles. Left out: `Redirect`,
/// `Disambig`, `NA`, and the classes of non-article pages (`Category`,
/// `Template`, `File`, `Portal`, `Project`, `Draft`, `Book`).
pub const ARTICLE_CLASSES: [&str; 12] = [
    "FA",
    "FL",
    "A",
    "GA",
    "Bplus",
    "B",
    "C",
    "Start",
    "Stub",
    "List",
    "Future",
    "Unassessed",
];

/// One subject's tagged articles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaggedSubject {
    /// As given, e.g. `mathematics` (the words between `Class` and
    /// `articles` in the tracking categories; their case matters).
    pub subject: String,
    /// Talk pages found in each quality class's category, by class.
    pub talk_pages_by_class: BTreeMap<String, usize>,
    /// The tagged articles' page IDs, ascending.
    pub page_ids: Vec<u64>,
}

/// The tagged articles of several subjects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTagged {
    pub subjects: Vec<TaggedSubject>,
    /// Title (with spaces) of every tagged article.
    pub titles: BTreeMap<u64, String>,
    /// Every subject's articles together, ascending.
    pub union: Vec<u64>,
    /// Tagged talk pages whose article was found only by following a
    /// redirect (the article was moved and the talk page was not).
    pub followed_moves: usize,
    /// Tagged talk pages with no article: the subject page is missing, a
    /// broken or double redirect, or outside the article namespace.
    pub talk_without_article: usize,
    /// Tagged pages that are not talk pages (banners put elsewhere).
    pub not_talk_pages: usize,
    /// SHA-256 of each table read, by name.
    pub table_sha256: BTreeMap<&'static str, String>,
}

impl ProjectTagged {
    /// Articles tagged by exactly `n` of the subjects, for `n` from 1.
    pub fn overlap_counts(&self) -> Vec<usize> {
        let mut by_page: HashMap<u64, usize> = HashMap::new();
        for subject in &self.subjects {
            for id in &subject.page_ids {
                *by_page.entry(*id).or_default() += 1;
            }
        }
        let mut counts = vec![0; self.subjects.len()];
        for n in by_page.values() {
            counts[n - 1] += 1;
        }
        counts
    }

    /// The page-ID manifest of the union: one `page_id<TAB>title` line per
    /// article.
    pub fn manifest(&self) -> String {
        let mut text = String::new();
        for id in &self.union {
            text.push_str(&format!("{id}\t{}\n", self.titles[id]));
        }
        text
    }
}

fn subject_key(subject: &str) -> Option<String> {
    let key = subject.trim().replace(' ', "_");
    let valid = !key.is_empty()
        && key.len() <= 200
        && !key.contains(['|', '#', '<', '>', '[', ']', '{', '}', '\n']);
    valid.then_some(key)
}

fn too_many() -> SqlDumpError {
    SqlDumpError::Row("too many tagged pages".into())
}

/// Find the articles tagged by each of `subjects` (e.g. `mathematics`,
/// `physics`, `Molecular Biology`), as their quality-class tracking
/// categories name them.
pub fn project_tagged_articles(
    tables: &DumpCategoryTables,
    subjects: &[String],
    progress: &mut dyn FnMut(TopicProgress),
) -> Result<ProjectTagged, DumpTopicError> {
    if subjects.is_empty() || subjects.len() > MAX_SUBJECTS {
        return Err(DumpTopicError::Invalid("1 to 64 subjects"));
    }
    let keys: Vec<String> = subjects
        .iter()
        .map(|subject| subject_key(subject).ok_or(DumpTopicError::Invalid("subject name")))
        .collect::<Result<_, _>>()?;
    // Category title → (subject index, class).
    let mut wanted: HashMap<Vec<u8>, (usize, &'static str)> = HashMap::new();
    for (index, key) in keys.iter().enumerate() {
        for class in ARTICLE_CLASSES {
            wanted.insert(
                format!("{class}-Class_{key}_articles").into_bytes(),
                (index, class),
            );
        }
    }
    let mut digests = BTreeMap::new();
    let tidy = |error: DumpTopicError| match error {
        DumpTopicError::Sql(_, SqlDumpError::Row(why)) if why == "too many tagged pages" => {
            DumpTopicError::TooLarge("tagged pages")
        }
        other => other,
    };

    // linktarget: the tracking categories' target IDs.
    let mut categories: HashMap<u64, (usize, &'static str)> = HashMap::new();
    read(
        &tables.linktarget,
        &LINKTARGET,
        1,
        progress,
        &mut digests,
        |row| {
            if field(row[1].as_i64(), "lt_namespace")? == NS_CATEGORY {
                if let Some(found) = wanted.get(field(row[2].as_bytes(), "lt_title")?) {
                    categories.insert(field(row[0].as_u64(), "lt_id")?, *found);
                }
            }
            Ok(())
        },
    )?;

    // categorylinks: the pages in them, with their subjects.
    let mut by_class: Vec<BTreeMap<String, usize>> = vec![BTreeMap::new(); keys.len()];
    let mut subject_bits: HashMap<u32, Vec<bool>> = HashMap::new();
    read(
        &tables.categorylinks,
        &CATEGORYLINKS,
        1,
        progress,
        &mut digests,
        |row| {
            let Some(&(subject, class)) = categories.get(&field(row[6].as_u64(), "cl_target_id")?)
            else {
                return Ok(());
            };
            let from = field(
                row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
                "cl_from",
            )?;
            *by_class[subject].entry(class.to_owned()).or_default() += 1;
            let bits = subject_bits
                .entry(from)
                .or_insert_with(|| vec![false; keys.len()]);
            bits[subject] = true;
            if subject_bits.len() > MAX_TAGGED {
                return Err(too_many());
            }
            Ok(())
        },
    )
    .map_err(tidy)?;

    // page, pass 1: the tagged talk pages' titles.
    let mut talk_titles: HashMap<Box<[u8]>, u32> = HashMap::new();
    let mut not_talk_pages = 0usize;
    read(&tables.page, &PAGE, 1, progress, &mut digests, |row| {
        let id = field(
            row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
            "page_id",
        )?;
        if !subject_bits.contains_key(&id) {
            return Ok(());
        }
        if field(row[1].as_i64(), "page_namespace")? == NS_TALK {
            talk_titles.insert(field(row[2].as_bytes(), "page_title")?.into(), id);
        } else {
            not_talk_pages += 1;
        }
        Ok(())
    })?;

    // page, pass 2: the articles with those titles (some are redirects).
    let mut article_of_talk: HashMap<u32, (u64, Box<[u8]>)> = HashMap::new();
    let mut moved: HashMap<u64, u32> = HashMap::new(); // redirect page → talk page
    read(&tables.page, &PAGE, 2, progress, &mut digests, |row| {
        if field(row[1].as_i64(), "page_namespace")? != NS_ARTICLE {
            return Ok(());
        }
        let title = field(row[2].as_bytes(), "page_title")?;
        let Some(&talk) = talk_titles.get(title) else {
            return Ok(());
        };
        let id = field(row[0].as_u64(), "page_id")?;
        if field(row[3].as_i64(), "page_is_redirect")? != 0 {
            moved.insert(id, talk);
        } else {
            article_of_talk.insert(talk, (id, title.into()));
        }
        Ok(())
    })?;

    // redirect: where moved articles went.
    let mut move_targets: HashMap<Box<[u8]>, Vec<u32>> = HashMap::new();
    if !moved.is_empty() {
        read(
            &tables.redirect,
            &REDIRECT,
            1,
            progress,
            &mut digests,
            |row| {
                let Some(&talk) = moved.get(&field(row[0].as_u64(), "rd_from")?) else {
                    return Ok(());
                };
                let interwiki = row[3].as_bytes().unwrap_or_default();
                if field(row[1].as_i64(), "rd_namespace")? == NS_ARTICLE && interwiki.is_empty() {
                    move_targets
                        .entry(field(row[2].as_bytes(), "rd_title")?.into())
                        .or_default()
                        .push(talk);
                }
                Ok(())
            },
        )?;
    }

    // page, pass 3: the moved articles' targets (not redirects themselves).
    let mut followed_moves = 0usize;
    if !move_targets.is_empty() {
        read(&tables.page, &PAGE, 3, progress, &mut digests, |row| {
            if field(row[1].as_i64(), "page_namespace")? != NS_ARTICLE
                || field(row[3].as_i64(), "page_is_redirect")? != 0
            {
                return Ok(());
            }
            let title = field(row[2].as_bytes(), "page_title")?;
            if let Some(talks) = move_targets.get(title) {
                let id = field(row[0].as_u64(), "page_id")?;
                for talk in talks {
                    if !article_of_talk.contains_key(talk) {
                        article_of_talk.insert(*talk, (id, title.into()));
                        followed_moves += 1;
                    }
                }
            }
            Ok(())
        })?;
    }

    let mut ids: Vec<BTreeSet<u64>> = vec![BTreeSet::new(); keys.len()];
    let mut titles = BTreeMap::new();
    let mut talk_without_article = 0usize;
    for talk in talk_titles.values() {
        let Some((article, title)) = article_of_talk.get(talk) else {
            talk_without_article += 1;
            continue;
        };
        titles.insert(*article, String::from_utf8_lossy(title).replace('_', " "));
        for (subject, tagged) in subject_bits[talk].iter().enumerate() {
            if *tagged {
                ids[subject].insert(*article);
            }
        }
    }
    let union: BTreeSet<u64> = ids.iter().flatten().copied().collect();
    Ok(ProjectTagged {
        subjects: subjects
            .iter()
            .zip(ids)
            .zip(by_class)
            .map(|((subject, ids), talk_pages_by_class)| TaggedSubject {
                subject: subject.clone(),
                talk_pages_by_class,
                page_ids: ids.into_iter().collect(),
            })
            .collect(),
        titles,
        union: union.into_iter().collect(),
        followed_moves,
        talk_without_article,
        not_talk_pages,
        table_sha256: digests,
    })
}

/// When an untagged article in a subject's category tree is taken: one of
/// its categories is mostly tagged articles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareRule {
    /// Smallest share of a category's articles that must be tagged, in
    /// percent (1–100).
    pub min_share_percent: u8,
    /// Fewest tagged articles a category needs to count, so a category of
    /// one or two articles decides nothing.
    pub min_tagged: usize,
}

/// One category of the tree, measured against the tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryShare {
    /// With the `Category:` prefix and spaces.
    pub name: String,
    /// Articles (not redirects) directly in the category.
    pub articles: usize,
    /// Of them, tagged.
    pub tagged: usize,
    /// Whether the category meets the rule.
    pub mostly_tagged: bool,
}

/// Untagged articles of mostly tagged categories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareAdditions {
    /// Every category given that exists, by name.
    pub categories: Vec<CategoryShare>,
    /// Added articles: page ID → (title, the category with the highest
    /// tagged share that admitted it).
    pub added: BTreeMap<u64, (String, String)>,
    /// Untagged articles of the categories that were not added.
    pub left_out: BTreeMap<u64, String>,
    /// Categories given that are not in the dump.
    pub missing_categories: usize,
    pub table_sha256: BTreeMap<&'static str, String>,
}

const MAX_SHARE_CATEGORIES: usize = 500_000;
const MAX_MEMBERSHIPS: usize = 10_000_000;

/// Measure each of `categories` (e.g. the categories a topic reached)
/// against `tagged`, and take the untagged articles of the categories
/// `rule` accepts.
pub fn mostly_tagged_category_members(
    tables: &DumpCategoryTables,
    categories: &[String],
    tagged: &BTreeSet<u64>,
    rule: ShareRule,
    progress: &mut dyn FnMut(TopicProgress),
) -> Result<ShareAdditions, DumpTopicError> {
    if !(1..=100).contains(&rule.min_share_percent) || rule.min_tagged == 0 {
        return Err(DumpTopicError::Invalid("share rule"));
    }
    if categories.len() > MAX_SHARE_CATEGORIES {
        return Err(DumpTopicError::TooLarge("categories"));
    }
    let mut index: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut names = Vec::new();
    for name in categories {
        let key = title_key(name, true);
        if key.is_empty() {
            return Err(DumpTopicError::Invalid("category name"));
        }
        if !index.contains_key(key.as_bytes()) {
            index.insert(key.clone().into_bytes(), names.len());
            names.push(format!("Category:{}", key.replace('_', " ")));
        }
    }
    let mut digests = BTreeMap::new();

    let mut targets: HashMap<u64, usize> = HashMap::new();
    read(
        &tables.linktarget,
        &LINKTARGET,
        1,
        progress,
        &mut digests,
        |row| {
            if field(row[1].as_i64(), "lt_namespace")? == NS_CATEGORY {
                if let Some(&at) = index.get(field(row[2].as_bytes(), "lt_title")?) {
                    targets.insert(field(row[0].as_u64(), "lt_id")?, at);
                }
            }
            Ok(())
        },
    )?;
    let found: BTreeSet<usize> = targets.values().copied().collect();

    let mut members: Vec<(u64, usize)> = Vec::new();
    read(
        &tables.categorylinks,
        &CATEGORYLINKS,
        1,
        progress,
        &mut digests,
        |row| {
            let Some(&at) = targets.get(&field(row[6].as_u64(), "cl_target_id")?) else {
                return Ok(());
            };
            if field(row[4].as_bytes(), "cl_type")? != b"page" {
                return Ok(());
            }
            members.push((field(row[0].as_u64(), "cl_from")?, at));
            if members.len() > MAX_MEMBERSHIPS {
                return Err(SqlDumpError::Row("too many category members".into()));
            }
            Ok(())
        },
    )
    .map_err(|error| match error {
        DumpTopicError::Sql(_, SqlDumpError::Row(why)) if why == "too many category members" => {
            DumpTopicError::TooLarge("category members")
        }
        other => other,
    })?;

    let wanted: HashSet<u64> = members.iter().map(|(page, _)| *page).collect();
    let mut titles: HashMap<u64, String> = HashMap::new();
    read(&tables.page, &PAGE, 1, progress, &mut digests, |row| {
        let id = field(row[0].as_u64(), "page_id")?;
        if wanted.contains(&id)
            && field(row[1].as_i64(), "page_namespace")? == NS_ARTICLE
            && field(row[3].as_i64(), "page_is_redirect")? == 0
        {
            let title = field(row[2].as_bytes(), "page_title")?;
            titles.insert(id, String::from_utf8_lossy(title).replace('_', " "));
        }
        Ok(())
    })?;

    let mut counts = vec![(0usize, 0usize); names.len()];
    members.retain(|(page, _)| titles.contains_key(page));
    members.sort_unstable();
    members.dedup();
    for (page, at) in &members {
        counts[*at].0 += 1;
        if tagged.contains(page) {
            counts[*at].1 += 1;
        }
    }
    let accepts = |(articles, tagged): (usize, usize)| {
        tagged >= rule.min_tagged && tagged * 100 >= articles * usize::from(rule.min_share_percent)
    };
    let mut added: BTreeMap<u64, (String, String)> = BTreeMap::new();
    let mut best: HashMap<u64, (u128, usize)> = HashMap::new();
    let mut left_out = BTreeMap::new();
    for (page, at) in &members {
        if tagged.contains(page) {
            continue;
        }
        let (articles, in_tags) = counts[*at];
        if accepts(counts[*at]) {
            // The highest share wins; ties go to the first name.
            let share = (in_tags as u128) * 1_000_000 / (articles as u128);
            let better = match best.get(page) {
                None => true,
                Some(&(old, old_at)) => share > old || (share == old && names[*at] < names[old_at]),
            };
            if better {
                best.insert(*page, (share, *at));
                added.insert(*page, (titles[page].clone(), names[*at].clone()));
            }
        } else {
            left_out.insert(*page, titles[page].clone());
        }
    }
    left_out.retain(|page, _| !added.contains_key(page));
    Ok(ShareAdditions {
        categories: found
            .iter()
            .map(|&at| CategoryShare {
                name: names[at].clone(),
                articles: counts[at].0,
                tagged: counts[at].1,
                mostly_tagged: accepts(counts[at]),
            })
            .collect(),
        added,
        left_out,
        missing_categories: names.len() - found.len(),
        table_sha256: digests,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dump_categories::fixtures::{gz, link, page};

    /// Mathematics tags: Algebra (talk 50, Start), Ring (talk 51, Stub;
    /// the article "Ring" redirects to "Ring (mathematics)" 3), Ghost (talk
    /// 52, B; no article), Topology (talk 53, Redirect-Class: not taken),
    /// a template's talk page 60 (ns 11; not a talk page of an article).
    /// Physics tags: Algebra again (talk 50, C) and Force (talk 54, GA).
    fn fixture(dir: &std::path::Path) -> DumpCategoryTables {
        let tables = DumpCategoryTables::in_dir(dir, "testwiki", "20261101");
        gz(
            &tables.page,
            &PAGE,
            &[
                page(1, 0, "Algebra", false),
                page(2, 0, "Ring", true),
                page(3, 0, "Ring_(mathematics)", false),
                page(4, 0, "Topology", false),
                page(5, 0, "Force", false),
                page(6, 0, "Untagged", false),
                page(50, 1, "Algebra", false),
                page(51, 1, "Ring", false),
                page(52, 1, "Ghost", false),
                page(53, 1, "Topology", false),
                page(54, 1, "Force", false),
                page(60, 11, "Infobox", false),
            ],
        );
        gz(
            &tables.linktarget,
            &LINKTARGET,
            &[
                "(1,14,'Start-Class_mathematics_articles')".into(),
                "(2,14,'Stub-Class_mathematics_articles')".into(),
                "(3,14,'B-Class_mathematics_articles')".into(),
                "(4,14,'Redirect-Class_mathematics_articles')".into(),
                "(5,14,'C-Class_physics_articles')".into(),
                "(6,14,'GA-Class_physics_articles')".into(),
                "(7,0,'Start-Class_mathematics_articles')".into(),
            ],
        );
        gz(
            &tables.categorylinks,
            &CATEGORYLINKS,
            &[
                link(50, "page", 1),
                link(51, "page", 2),
                link(52, "page", 3),
                link(53, "page", 4),
                link(60, "page", 1),
                link(50, "page", 5),
                link(54, "page", 6),
                link(6, "page", 7),
            ],
        );
        gz(
            &tables.redirect,
            &REDIRECT,
            &["(2,0,'Ring_(mathematics)','','')".into()],
        );
        tables
    }

    fn subjects(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn tagged_talk_pages_give_their_articles_per_subject() {
        let dir = tempfile::tempdir().unwrap();
        let tables = fixture(dir.path());
        let found =
            project_tagged_articles(&tables, &subjects(&["mathematics", "physics"]), &mut |_| {})
                .unwrap();
        let maths = &found.subjects[0];
        // Algebra, and Ring followed through its move; not the ghost or
        // the Redirect-Class Topology.
        assert_eq!(maths.page_ids, vec![1, 3]);
        assert_eq!(maths.talk_pages_by_class["Start"], 2); // Algebra and the template talk
        assert_eq!(maths.talk_pages_by_class["Stub"], 1);
        assert!(!maths.talk_pages_by_class.contains_key("Redirect"));
        assert_eq!(found.subjects[1].page_ids, vec![1, 5]);
        assert_eq!(found.union, vec![1, 3, 5]);
        assert_eq!(found.titles[&3], "Ring (mathematics)");
        assert_eq!(found.followed_moves, 1);
        assert_eq!(found.talk_without_article, 1); // Ghost
        assert_eq!(found.not_talk_pages, 1); // the template talk page
        assert_eq!(found.overlap_counts(), vec![2, 1]); // Algebra in both
        assert_eq!(
            found.manifest(),
            "1\tAlgebra\n3\tRing (mathematics)\n5\tForce\n"
        );
        assert_eq!(found.table_sha256.len(), 4);
        // The same tables give the same result.
        assert_eq!(
            project_tagged_articles(&tables, &subjects(&["mathematics", "physics"]), &mut |_| {})
                .unwrap(),
            found
        );
    }

    #[test]
    fn subject_names_with_spaces_match_the_categories_and_bad_ones_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let tables = fixture(dir.path());
        // "physics" with spaces trimmed is the same key; case matters.
        let found =
            project_tagged_articles(&tables, &subjects(&[" physics "]), &mut |_| {}).unwrap();
        assert_eq!(found.subjects[0].page_ids, vec![1, 5]);
        let none = project_tagged_articles(&tables, &subjects(&["Physics"]), &mut |_| {}).unwrap();
        assert!(none.union.is_empty());
        for bad in [vec![], subjects(&[""]), subjects(&["a|b"])] {
            assert!(matches!(
                project_tagged_articles(&tables, &bad, &mut |_| {}),
                Err(DumpTopicError::Invalid(_))
            ));
        }
    }

    #[test]
    fn untagged_articles_of_mostly_tagged_categories_are_added() {
        let dir = tempfile::tempdir().unwrap();
        let tables = DumpCategoryTables::in_dir(dir.path(), "testwiki", "20261101");
        gz(
            &tables.page,
            &PAGE,
            &[
                page(1, 0, "Graph", false),
                page(2, 0, "Tree_(graph_theory)", false),
                page(3, 0, "Planar_cover", false),
                page(4, 0, "Old_name", true),
                page(5, 0, "Die_Hard", false),
                page(6, 0, "Heist_film", false),
                page(7, 0, "Matrix", false),
                page(100, 14, "Graph_theory", false),
            ],
        );
        gz(
            &tables.linktarget,
            &LINKTARGET,
            &[
                "(1,14,'Graph_theory')".into(),
                "(2,14,'Films')".into(),
                "(3,14,'Linear_algebra')".into(),
            ],
        );
        gz(
            &tables.categorylinks,
            &CATEGORYLINKS,
            &[
                link(1, "page", 1),
                link(2, "page", 1),
                link(3, "page", 1),
                link(4, "page", 1),
                link(100, "subcat", 1),
                link(5, "page", 2),
                link(6, "page", 2),
                link(1, "page", 2),
                link(7, "page", 3),
            ],
        );
        let tagged: BTreeSet<u64> = [1, 2, 7].into();
        let categories = subjects(&[
            "Category:Graph theory",
            "Films",
            "Linear algebra",
            "Category:Nowhere",
        ]);
        let rule = ShareRule {
            min_share_percent: 50,
            min_tagged: 2,
        };
        let found =
            mostly_tagged_category_members(&tables, &categories, &tagged, rule, &mut |_| {})
                .unwrap();
        // Graph theory: 3 articles (the redirect and subcategory do not
        // count), 2 tagged, so Planar cover is added.
        assert_eq!(
            found.added,
            BTreeMap::from([(
                3,
                (
                    "Planar cover".to_owned(),
                    "Category:Graph theory".to_owned()
                )
            )])
        );
        // Films: 1 of 3 tagged; Linear algebra: 1 of 1, but fewer than 2.
        assert_eq!(
            found.left_out,
            BTreeMap::from([(5, "Die Hard".to_owned()), (6, "Heist film".to_owned())])
        );
        assert_eq!(found.missing_categories, 1);
        let graph = &found.categories[0];
        assert_eq!(
            (graph.articles, graph.tagged, graph.mostly_tagged),
            (3, 2, true)
        );
        assert!(!found.categories[1].mostly_tagged);
        assert!(!found.categories[2].mostly_tagged);
        assert_eq!(found.table_sha256.len(), 3);
        for bad in [
            ShareRule {
                min_share_percent: 0,
                min_tagged: 1,
            },
            ShareRule {
                min_share_percent: 101,
                min_tagged: 1,
            },
            ShareRule {
                min_share_percent: 50,
                min_tagged: 0,
            },
        ] {
            assert!(matches!(
                mostly_tagged_category_members(&tables, &categories, &tagged, bad, &mut |_| {}),
                Err(DumpTopicError::Invalid(_))
            ));
        }
    }
}
