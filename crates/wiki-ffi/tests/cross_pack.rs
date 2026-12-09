//! MOBPACK-002: the library covers every installed pack, not only the
//! active one. A subject such as the enwiki maths series is 69 packs.

use std::fs;
use std::path::{Path, PathBuf};

use wiki_ffi::android::LibraryError;
use wiki_ffi::saved_offline::OfflineAvailability;

mod support;
use support::*;

fn install(library: &wiki_ffi::android::OfflineLibrary, pack: PathBuf) -> String {
    library
        .install_pack(pack.to_string_lossy().into_owned(), true)
        .unwrap()
        .snapshot_id
}

/// Two maths packs: "Hypotenuse" is in the first, and the second's
/// "Right angle" links to it; "Triangle" is in both, at two revisions.
fn two_packs(dir: &Path) -> (PathBuf, PathBuf) {
    let mut hypotenuse = article(
        10,
        "Hypotenuse",
        "The hypotenuse is the side of a right triangle opposite the right angle.",
    );
    hypotenuse.revision.revision_id = 9010;
    let mut old_triangle = article(11, "Triangle", "A triangle is a polygon with three edges.");
    old_triangle.revision.revision_id = 9011;
    let first = build_pack_of(dir, "maths-01", vec![hypotenuse, old_triangle]);

    let mut right_angle = article(
        20,
        "Right angle",
        "A right angle is a quarter turn; a triangle with one has a hypotenuse.",
    );
    right_angle.revision.revision_id = 9020;
    right_angle.rendered_html = concat!(
        "<article><p>A right angle is a quarter turn; a triangle with one has a ",
        "<a href=\"./Hypotenuse\">hypotenuse</a>.</p></article>"
    )
    .into();
    let mut new_triangle = article(11, "Triangle", "A triangle is a polygon with three edges.");
    new_triangle.revision.revision_id = 9111;
    let second = build_pack_of(dir, "maths-02", vec![right_angle, new_triangle]);
    (first, second)
}

#[test]
fn search_and_reading_cover_every_installed_pack() {
    let dir = test_dir("cross-pack");
    let (first, second) = two_packs(&dir.0);
    let library = library(&dir.0);
    install(&library, first);
    install(&library, second);

    // No pack is active yet: every installed pack is still searched.
    assert_eq!(library.active_snapshot().unwrap(), None);
    // Both packs are verified and opened together, once.
    assert_eq!(library.prepare_packs().unwrap(), 2);
    assert_eq!(library.prepare_packs().unwrap(), 2);
    let hits = library.search("hypotenuse".into(), 10).unwrap();
    let found: Vec<_> = hits
        .iter()
        .map(|hit| (hit.title.as_str(), hit.snapshot_id.as_str()))
        .collect();
    // The article titled as asked comes first, though another pack's
    // article mentions the word too.
    assert_eq!(found[0], ("Hypotenuse", "maths-01"));
    assert!(found.contains(&("Right angle", "maths-02")), "{found:?}");

    library.activate("maths-02".into()).unwrap();
    // An article of another pack opens, and a link from the active pack
    // into it resolves.
    let page = library.open_page("enwiki".into(), 10).unwrap().unwrap();
    assert_eq!(
        (page.title.as_str(), page.revision_id),
        ("Hypotenuse", 9010)
    );
    let linked = library
        .open_reader_title("enwiki".into(), "Hypotenuse".into(), false)
        .unwrap()
        .unwrap();
    assert_eq!(linked.page_id, 10);
    assert_eq!(
        library
            .article_offline_status("enwiki".into(), 10, false)
            .unwrap()
            .availability,
        OfflineAvailability::PackOwned
    );

    // An article in two packs is listed once, from the active pack, and
    // that is the copy that opens.
    let triangles: Vec<_> = library
        .search("triangle".into(), 10)
        .unwrap()
        .into_iter()
        .filter(|hit| hit.page_id == 11)
        .collect();
    assert_eq!(triangles.len(), 1, "{triangles:?}");
    assert_eq!(
        (triangles[0].revision_id, triangles[0].snapshot_id.as_str()),
        (9111, "maths-02")
    );
    let opened = library.open_page("enwiki".into(), 11).unwrap().unwrap();
    assert_eq!(opened.revision_id, 9111);

    // With the other pack active, its copy is the one listed and opened.
    library.activate("maths-01".into()).unwrap();
    let triangle = library
        .search("triangle".into(), 10)
        .unwrap()
        .into_iter()
        .find(|hit| hit.page_id == 11)
        .unwrap();
    assert_eq!(
        (triangle.revision_id, triangle.snapshot_id.as_str()),
        (9011, "maths-01")
    );
    assert_eq!(
        library
            .open_page("enwiki".into(), 11)
            .unwrap()
            .unwrap()
            .revision_id,
        9011
    );

    // A removed pack's articles are gone; the limit still holds.
    library.remove_pack("maths-02".into()).unwrap();
    assert!(library
        .search("hypotenuse".into(), 10)
        .unwrap()
        .iter()
        .all(|hit| hit.snapshot_id == "maths-01"));
    assert_eq!(library.open_page("enwiki".into(), 20).unwrap(), None);
    assert_eq!(library.search("triangle".into(), 1).unwrap().len(), 1);
}

#[test]
fn an_image_is_read_from_the_pack_its_article_came_from() {
    let dir = test_dir("cross-pack-images");
    let library = library(&dir.0);
    install(&library, build_pack(&dir.0, "moon-pack"));
    install(&library, build_image_pack(&dir.0, "images-pack"));
    library.activate("moon-pack".into()).unwrap();

    let page = library.open_page("enwiki".into(), 3).unwrap().unwrap();
    assert_eq!(page.title, "Right triangle");
    let red = page.images.get("Red_square.png").unwrap();
    assert_eq!(red, &red_png_sha256());
    let image = library.read_image(red.clone()).unwrap().unwrap();
    assert_eq!(image.mime, "image/png");
    assert_eq!(image.bytes, RED_PNG);
    // Found again after an article of the active pack was opened.
    library.open_page("enwiki".into(), 1).unwrap().unwrap();
    assert_eq!(
        library.read_image(red.clone()).unwrap().unwrap().bytes,
        RED_PNG
    );
    assert_eq!(library.read_image("0".repeat(64)).unwrap(), None);
}

fn shard_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(shard_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "shard") {
            found.push(path);
        }
    }
    found
}

#[test]
fn a_damaged_pack_is_left_out_of_search_unless_it_is_the_active_one() {
    let dir = test_dir("cross-pack-damaged");
    let (first, second) = two_packs(&dir.0);
    let library = library(&dir.0);
    install(&library, first);
    install(&library, second);
    library.activate("maths-02".into()).unwrap();

    // Damage the inactive pack before it was ever opened.
    let snapshot = dir.0.join("library/snapshots/maths-01");
    let shards = shard_files(&snapshot);
    assert!(!shards.is_empty());
    for shard in shards {
        let mut bytes = fs::read(&shard).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0x55;
        fs::write(&shard, bytes).unwrap();
    }
    // Preparing opens only the sound pack.
    assert_eq!(library.prepare_packs().unwrap(), 1);
    let hits = library.search("hypotenuse".into(), 10).unwrap();
    assert!(
        hits.iter().all(|hit| hit.snapshot_id == "maths-02"),
        "{hits:?}"
    );
    assert!(!hits.is_empty());
    assert_eq!(library.open_page("enwiki".into(), 10).unwrap(), None);
    // Activating it still fails, as before.
    assert_eq!(
        library.activate("maths-01".into()),
        Err(LibraryError::VerificationFailed)
    );
    assert_eq!(
        library.active_snapshot().unwrap().as_deref(),
        Some("maths-02")
    );
}

/// A search shows the articles holding every word of the query, from any
/// pack; only when none holds them all does an article with just some of
/// them appear (the A54: "A* algorithm" listed every article with "a").
#[test]
fn a_search_shows_articles_with_every_word_before_any_with_some() {
    let dir = test_dir("all-words");
    let (first, second) = two_packs(&dir.0);
    let library = library(&dir.0);
    install(&library, first);
    install(&library, second);
    let titles = |query: &str| -> Vec<String> {
        let mut titles: Vec<String> = library
            .search(query.into(), 20)
            .unwrap()
            .into_iter()
            .map(|hit| hit.title)
            .collect();
        titles.sort();
        titles
    };

    // "right" and "hypotenuse" are both only in these two, one per pack.
    assert_eq!(titles("right hypotenuse"), ["Hypotenuse", "Right angle"]);
    // "quarter" is only in "Right angle", which also says "triangle":
    // "Triangle" itself, which has no "quarter", is left out.
    assert_eq!(titles("quarter triangle"), ["Right angle"]);
    // No article has both "polygon" and "quarter": any word will do.
    assert_eq!(titles("polygon quarter"), ["Right angle", "Triangle"]);
}
