//! Opt-in check that real packs on this machine install into one library
//! under the current rules (TRUST-003, ADR 0012): set `FOUNDATION_REAL_PACKS`
//! to `FWPACK02` paths separated by `:` (image volumes before the article
//! packs that use them) and run with `--ignored`. Nothing is downloaded;
//! the packs are streamed and stay where they are. Use absolute paths: the
//! test runs from the crate directory. Official packs must verify against
//! the built-in publisher keys.

mod support;

use support::{install, test_dir};
use wiki_pack_format::v2::container::read_header;
use wiki_pack_format::v2::manifest::IMAGE_PREFIX;

#[test]
#[ignore = "needs real packs: FOUNDATION_REAL_PACKS=a.wpack:b.wpack"]
fn real_packs_install_and_serve_every_image() {
    let paths = std::env::var("FOUNDATION_REAL_PACKS").expect("FOUNDATION_REAL_PACKS");
    let dir = test_dir("real-packs");
    let library = support::library(&dir.0);
    for path in paths.split(':').filter(|p| !p.is_empty()) {
        let path = std::path::Path::new(path);
        let started = std::time::Instant::now();
        let pack = install(&library, path).unwrap_or_else(|error| panic!("{path:?}: {error:?}"));
        let took = started.elapsed();
        let header = read_header(&mut std::fs::File::open(path).unwrap(), u64::MAX).unwrap();
        let mut served = std::collections::BTreeMap::<String, usize>::new();
        for object in &header.manifest.objects {
            if let Some(digest) = object.path.strip_prefix(IMAGE_PREFIX) {
                let image = library
                    .read_image(digest.to_owned())
                    .unwrap()
                    .unwrap_or_else(|| panic!("{path:?}: image {digest} not served"));
                *served.entry(image.mime).or_default() += 1;
            }
        }
        println!(
            "{path:?}: {} v{} ({:?}, \"{}\"), {} articles, images served {served:?}, in {took:?}",
            pack.lineage, pack.version, pack.kind, pack.trust_label, pack.articles
        );
    }
    let listed = library.list_packs().unwrap();
    for pack in &listed {
        assert!(pack.available, "{}", pack.lineage);
        assert!(
            pack.missing_volumes.is_empty(),
            "{}: {:?}",
            pack.lineage,
            pack.missing_volumes
        );
    }
    println!("{} packs installed", listed.len());
}
