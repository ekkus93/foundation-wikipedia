//! MOBPACK-002: the library covers every installed pack, not only the
//! active one. A subject such as the enwiki maths series is 69 packs.

use std::fs;
use std::path::{Path, PathBuf};

use wiki_ffi::android::{LibraryError, OfflineLibrary};
use wiki_ffi::saved_offline::OfflineAvailability;

mod support;
use support::*;

/// Install `pack` and return its digest.
fn add(library: &OfflineLibrary, pack: PathBuf) -> String {
    install(library, &pack).unwrap().digest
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
    let maths_01 = add(&library, first);
    let maths_02 = add(&library, second);

    let hits = library.search("hypotenuse".into(), 10).unwrap();
    let found: Vec<_> = hits
        .iter()
        .map(|hit| (hit.title.as_str(), hit.pack.as_str()))
        .collect();
    // The article titled as asked comes first, though another pack's
    // article mentions the word too.
    assert_eq!(found[0], ("Hypotenuse", maths_01.as_str()));
    assert!(
        found.contains(&("Right angle", maths_02.as_str())),
        "{found:?}"
    );

    // An article of either pack opens, and a link between packs resolves.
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

    // An article in two packs is listed once: the newer revision, which is
    // the copy that opens, whichever pack was installed first.
    let triangles: Vec<_> = library
        .search("triangle".into(), 10)
        .unwrap()
        .into_iter()
        .filter(|hit| hit.page_id == 11)
        .collect();
    assert_eq!(triangles.len(), 1, "{triangles:?}");
    assert_eq!(
        (triangles[0].revision_id, triangles[0].pack.as_str()),
        (9111, maths_02.as_str())
    );
    assert_eq!(
        library
            .open_page("enwiki".into(), 11)
            .unwrap()
            .unwrap()
            .revision_id,
        9111
    );

    // A removed pack's articles are gone, and the copy it beat returns.
    library.remove_pack(maths_02).unwrap();
    assert!(library
        .search("hypotenuse".into(), 10)
        .unwrap()
        .iter()
        .all(|hit| hit.pack == maths_01));
    assert_eq!(library.open_page("enwiki".into(), 20).unwrap(), None);
    let triangle = library
        .search("triangle".into(), 10)
        .unwrap()
        .into_iter()
        .find(|hit| hit.page_id == 11)
        .unwrap();
    assert_eq!((triangle.revision_id, triangle.pack), (9011, maths_01));
    assert_eq!(library.search("triangle".into(), 1).unwrap().len(), 1);
}

#[test]
fn the_newer_copy_wins_in_either_install_order() {
    let dir = test_dir("cross-pack-order");
    let (first, second) = two_packs(&dir.0);
    let library = library(&dir.0);
    add(&library, second);
    add(&library, first);
    assert_eq!(
        library
            .open_page("enwiki".into(), 11)
            .unwrap()
            .unwrap()
            .revision_id,
        9111
    );
    let triangles = library
        .search("triangle".into(), 10)
        .unwrap()
        .into_iter()
        .filter(|hit| hit.page_id == 11)
        .count();
    assert_eq!(triangles, 1);
}

#[test]
fn an_image_is_read_from_its_volume_whichever_pack_was_opened() {
    let dir = test_dir("cross-pack-images");
    let library = library(&dir.0);
    add(&library, build_pack(&dir.0, "moon-pack"));
    install_image_pack(&library, &dir.0, "images-pack");

    let page = library.open_page("enwiki".into(), 3).unwrap().unwrap();
    assert_eq!(page.title, "Right triangle");
    let red = page.images.get("Red_square.png").unwrap();
    assert_eq!(red, &red_png_sha256());
    let image = library.read_image(red.clone()).unwrap().unwrap();
    assert_eq!(image.mime, "image/png");
    assert_eq!(image.bytes, RED_PNG);
    // Found again after an article of another pack was opened.
    library.open_page("enwiki".into(), 1).unwrap().unwrap();
    assert_eq!(
        library.read_image(red.clone()).unwrap().unwrap().bytes,
        RED_PNG
    );
    assert_eq!(library.read_image("0".repeat(64)).unwrap(), None);
}

fn pack_file(dir: &Path, digest: &str) -> PathBuf {
    dir.join("library/library/packs")
        .join(format!("{digest}.wpack"))
}

#[test]
fn a_damaged_article_is_refused_never_served() {
    let dir = test_dir("cross-pack-damaged");
    let (first, second) = two_packs(&dir.0);
    let library = library(&dir.0);
    let maths_01 = add(&library, first);
    add(&library, second);

    // Damage the end of the first pack (its shard holds the articles).
    let path = pack_file(&dir.0, &maths_01);
    let mut bytes = fs::read(&path).unwrap();
    let end = bytes.len();
    for byte in &mut bytes[end - 400..end - 300] {
        *byte ^= 0x55;
    }
    fs::write(&path, bytes).unwrap();
    // Either article of that pack is refused or still intact; it is never
    // served altered.
    for page_id in [10, 11] {
        match library.open_page("enwiki".into(), page_id) {
            Err(LibraryError::VerificationFailed) => {}
            Ok(Some(page)) => assert!(page.html.contains("triangle")),
            other => panic!("{page_id}: {other:?}"),
        }
    }
    // The other pack is untouched.
    assert!(library.open_page("enwiki".into(), 20).unwrap().is_some());
}

#[test]
fn a_pack_whose_file_is_gone_drops_out_and_the_other_copy_takes_over() {
    let dir = test_dir("cross-pack-missing");
    let (first, second) = two_packs(&dir.0);
    let library = library(&dir.0);
    let maths_01 = add(&library, first);
    let maths_02 = add(&library, second);
    drop(library);

    let path = pack_file(&dir.0, &maths_02);
    let held = dir.0.join("held.wpack");
    fs::rename(&path, &held).unwrap();
    let library = support::library(&dir.0);
    let listed = library.list_packs().unwrap();
    let gone = listed.iter().find(|p| p.digest == maths_02).unwrap();
    assert!(!gone.available);
    assert_eq!(library.open_page("enwiki".into(), 20).unwrap(), None);
    let triangle = library
        .search("triangle".into(), 10)
        .unwrap()
        .into_iter()
        .find(|hit| hit.page_id == 11)
        .unwrap();
    assert_eq!(
        (triangle.revision_id, triangle.pack.as_str()),
        (9011, maths_01.as_str())
    );
    drop(library);

    // When the file returns, so does the pack.
    fs::rename(&held, &path).unwrap();
    let library = support::library(&dir.0);
    assert!(library.list_packs().unwrap().iter().all(|p| p.available));
    assert_eq!(
        library
            .open_page("enwiki".into(), 11)
            .unwrap()
            .unwrap()
            .revision_id,
        9111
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
    add(&library, first);
    add(&library, second);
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
