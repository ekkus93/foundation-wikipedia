//! Opt-in check that real packs on this machine still install under the
//! current media rules (TRUST-003): set `FOUNDATION_REAL_PACKS` to one or
//! more `.wpack` paths separated by `:` and run with `--ignored`. Nothing
//! here downloads anything; the packs stay where they are. Use absolute
//! paths: the test runs from the crate directory.

mod support;

use support::test_dir;
use wiki_ffi::android::OfflineLibrary;

#[test]
#[ignore = "needs real packs: FOUNDATION_REAL_PACKS=a.wpack:b.wpack"]
fn real_packs_install_and_serve_every_image() {
    let paths = std::env::var("FOUNDATION_REAL_PACKS").expect("FOUNDATION_REAL_PACKS");
    for (n, path) in paths.split(':').filter(|p| !p.is_empty()).enumerate() {
        let dir = test_dir(&format!("real-pack-{n}"));
        let library =
            OfflineLibrary::new(dir.0.join("library").to_string_lossy().into_owned()).unwrap();
        let installed = library
            .install_pack(path.to_owned(), true)
            .unwrap_or_else(|error| panic!("{path}: {error:?}"));
        library.activate(installed.snapshot_id.clone()).unwrap();
        let index = dir
            .0
            .join("library/snapshots")
            .join(&installed.snapshot_id)
            .join("media/index.json");
        let mut types = std::collections::BTreeMap::<String, usize>::new();
        if let Ok(bytes) = std::fs::read(&index) {
            for image in wiki_store::pack_media::parse_media_index(&bytes).unwrap() {
                let digest = image.sha256.clone();
                let served = library.read_image(digest).unwrap().expect("listed image");
                assert_eq!(served.mime, image.mime, "{path}: {}", image.sha256);
                *types.entry(image.mime).or_default() += 1;
            }
        }
        println!(
            "{path}: installed {} ({} articles), images served: {types:?}",
            installed.snapshot_id, installed.articles
        );
    }
}

/// Opt-in check that a real signed official pack installs as the app's
/// download path installs it (UPD-001): set `FOUNDATION_REAL_OFFICIAL_PACK`
/// to an absolute `.wpack` path with its signature beside it as
/// `<path>.sig`. The signature must verify against the built-in publisher
/// keys; nothing is downloaded.
#[test]
#[ignore = "needs a real signed pack: FOUNDATION_REAL_OFFICIAL_PACK=a.wpack (with a.wpack.sig)"]
fn a_real_signed_official_pack_installs_as_verified_publisher() {
    use wiki_pack_format::signature::{PackSignature, OFFICIAL_KEYS};
    use wiki_pack_format::trust::TrustStatus;
    use wiki_store::pack_install::{install_official_pack, PublisherProof};

    let path =
        std::env::var("FOUNDATION_REAL_OFFICIAL_PACK").expect("FOUNDATION_REAL_OFFICIAL_PACK");
    let signature = PackSignature::parse(&std::fs::read(format!("{path}.sig")).unwrap()).unwrap();
    let dir = test_dir("real-official-pack");
    let root = dir.0.join("library");
    std::fs::create_dir_all(&root).unwrap();
    let mut file = std::fs::File::open(&path).unwrap();
    let size = file.metadata().unwrap().len();
    let mut reviewed = None;
    let installed = install_official_pack(
        &root,
        &mut file,
        size,
        PublisherProof {
            signature: &signature,
            keyring: OFFICIAL_KEYS,
        },
        |review| {
            reviewed = Some(review.trust);
            true
        },
    )
    .unwrap_or_else(|error| panic!("{path}: {error:?}"));
    assert_eq!(reviewed, Some(TrustStatus::VerifiedPublisher));
    assert_eq!(installed.trust, TrustStatus::VerifiedPublisher);

    let library = OfflineLibrary::new(root.to_string_lossy().into_owned()).unwrap();
    let listed = library.list_packs().unwrap();
    let pack = listed
        .iter()
        .find(|pack| pack.snapshot_id == installed.snapshot_id)
        .expect("listed");
    assert_eq!(pack.trust_label, TrustStatus::VerifiedPublisher.label());
    library.activate(installed.snapshot_id.clone()).unwrap();
    let index = root
        .join("snapshots")
        .join(&installed.snapshot_id)
        .join("media/index.json");
    let mut images = 0;
    if let Ok(bytes) = std::fs::read(&index) {
        for image in wiki_store::pack_media::parse_media_index(&bytes).unwrap() {
            let served = library
                .read_image(image.sha256.clone())
                .unwrap()
                .expect("listed image");
            assert_eq!(served.mime, image.mime);
            images += 1;
        }
    }
    let source = &installed.manifest.metadata.source;
    println!(
        "{path}: installed {} as {:?} (\"{}\"), {} articles, {images} images served, source {source:?}",
        installed.snapshot_id,
        installed.trust,
        pack.trust_label,
        installed.manifest.metadata.counts.articles,
    );
}
