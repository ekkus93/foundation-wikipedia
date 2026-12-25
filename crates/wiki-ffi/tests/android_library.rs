//! MOB-001 host tests of the Kotlin-callable offline library API.

use std::fs;
use std::path::{Path, PathBuf};

use wiki_ffi::android::{
    pack_trust_description, pack_trust_label, LibraryError, OfflineLibrary, PackKind, PackTrust,
};
use wiki_model::ArticleKey;

mod support;
use support::*;

#[test]
fn install_search_and_open_through_the_exported_api() {
    let dir = test_dir("lifecycle");
    let pack = build_pack(&dir.0, "moon-pack");
    let library = library(&dir.0);

    // Nothing installed: nothing found, not an error.
    assert!(library.search("moon".into(), 10).unwrap().is_empty());
    let declined = std::sync::Arc::new(Reviewer {
        decline: true,
        ..Default::default()
    });
    assert_eq!(
        library.install_pack_stream(source(&pack), declined, 1 << 30),
        Err(LibraryError::ConfirmationRequired)
    );
    let installed = install(&library, &pack).unwrap();
    assert_eq!(installed.pack_id, "moon-pack");
    assert_eq!(installed.lineage, "enwiki/moon-pack");
    assert_eq!(installed.project, "enwiki");
    assert_eq!(installed.kind, PackKind::Articles);
    assert_eq!(installed.trust, PackTrust::CustomIntegrityVerified);
    assert_eq!(installed.trust_label, "Custom — integrity verified");
    assert_eq!(installed.articles, 2);
    assert!(installed.available);
    let listed = library.list_packs().unwrap();
    assert_eq!(listed, vec![installed.clone()]);
    assert_eq!(
        install(&library, &pack),
        Err(LibraryError::AlreadyInstalled)
    );

    // Installed packs are searched at once; there is nothing to activate.
    let hits = library.search("gravity".into(), 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].page_id, hits[0].title.as_str()), (2, "Tide"));
    assert_eq!(hits[0].pack, installed.digest);
    let page = library.open_page("enwiki".into(), 1).unwrap().unwrap();
    assert_eq!(page.title, "Moon");
    assert_eq!(page.revision_id, 7001);
    assert!(page.html.contains("orbits the Earth"));
    assert_eq!(library.open_page("enwiki".into(), 99).unwrap(), None);

    // A new instance (app restart) finds the same library.
    drop(library);
    let restarted = self::library(&dir.0);
    assert_eq!(restarted.list_packs().unwrap(), listed);
    assert_eq!(restarted.search("moon".into(), 10).unwrap().len(), 2);
}

/// REM-004: a custom pack's lineage and version are claims, so a custom
/// version 2 installs beside version 1 instead of deleting it; the newer
/// revision is the one read. (An official publisher's newer version still
/// replaces its older one: `official_pack_tests` in the library.)
#[test]
fn a_custom_rebuild_installs_beside_the_earlier_one_and_its_newer_revision_reads() {
    let dir = test_dir("versions");
    let library = library(&dir.0);
    let mut moon = article(1, "Moon", "The Moon orbits the Earth.");
    let v1 = build_pack_version(&dir.0, "moon-pack", 1, vec![moon.clone()]);
    moon.revision.revision_id = 9001;
    let v2 = build_pack_version(&dir.0, "moon-pack", 2, vec![moon]);
    let older = install(&library, &v1).unwrap();
    let newer = install(&library, &v2).unwrap();
    assert_eq!(library.list_packs().unwrap(), vec![older, newer]);
    assert_eq!(
        library
            .open_page("enwiki".into(), 1)
            .unwrap()
            .unwrap()
            .revision_id,
        9001
    );
    assert_eq!(install(&library, &v1), Err(LibraryError::AlreadyInstalled));
}

#[test]
fn invalid_input_and_corruption_fail_closed() {
    let dir = test_dir("invalid");
    assert!(matches!(
        OfflineLibrary::new("relative/dir".into()),
        Err(LibraryError::InvalidInput)
    ));
    let library = library(&dir.0);
    let reviewer = || std::sync::Arc::new(Reviewer::default());
    assert_eq!(
        library.install_pack_file("relative.wpack".into(), reviewer(), 1 << 30),
        Err(LibraryError::InvalidInput)
    );
    assert_eq!(
        library.install_pack_file(
            dir.0.join("missing.wpack").to_string_lossy().into(),
            reviewer(),
            1 << 30
        ),
        Err(LibraryError::InvalidInput)
    );
    let garbage = dir.0.join("garbage.wpack");
    fs::write(&garbage, b"not a pack").unwrap();
    assert_eq!(
        install(&library, &garbage),
        Err(LibraryError::VerificationFailed)
    );
    assert_eq!(
        library.remove_pack("0".repeat(64)),
        Err(LibraryError::NotInstalled)
    );
    assert_eq!(
        library.open_page("Not A Project".into(), 1),
        Err(LibraryError::InvalidInput)
    );

    let pack = build_pack(&dir.0, "moon-pack");
    let digest = install(&library, &pack).unwrap().digest;
    for (query, limit) in [("", 5), ("   ", 5), ("moon", 0)] {
        assert_eq!(
            library.search(query.into(), limit),
            Err(LibraryError::InvalidInput)
        );
    }
    assert_eq!(
        library.search("x".repeat(1025), 5),
        Err(LibraryError::InvalidInput)
    );

    // Corrupt the installed articles: a restarted library refuses to show
    // them.
    damage_object(
        &installed_file(&dir.0, &digest),
        wiki_pack_format::v2::manifest::ARTICLE_SHARD,
        3,
    );
    drop(library);
    let restarted = self::library(&dir.0);
    let last = restarted.search("moon".into(), 5).unwrap();
    let damaged = last.iter().any(|hit| {
        restarted.open_page(hit.project.clone(), hit.page_id)
            == Err(LibraryError::VerificationFailed)
    });
    assert!(damaged, "the damaged article was refused");
}

fn android_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic/wpack/android-sample.wpack")
}

/// The Android instrumented test installs this committed pack. It must stay
/// exactly what the builder above produces; regenerate after an intentional
/// change with `WPACK_WRITE_FIXTURE=1 cargo test -p wiki-ffi --test
/// android_library committed_android_fixture` and update its provenance hash.
#[test]
fn committed_android_fixture_matches_the_builder() {
    let first = test_dir("fixture-a");
    let second = test_dir("fixture-b");
    let bytes = fs::read(build_pack(&first.0, "android-sample")).unwrap();
    assert_eq!(
        bytes,
        fs::read(build_pack(&second.0, "android-sample")).unwrap(),
        "the pack builder must be deterministic"
    );
    if std::env::var_os("WPACK_WRITE_FIXTURE").is_some() {
        fs::write(android_fixture_path(), &bytes).unwrap();
    }
    assert_eq!(fs::read(android_fixture_path()).unwrap(), bytes);
}

fn android_fixture_v2_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic/wpack/android-sample-v2.wpack")
}

/// REM-004.5: a second custom build of the Android sample (same lineage,
/// version 2, newer revisions), for the folder-import test that both
/// custom builds install side by side. Regenerate like the first fixture.
#[test]
fn committed_android_v2_fixture_matches_the_builder() {
    let build = |name: &str| {
        let dir = test_dir(name);
        let path = build_pack_version_at(&dir.0, "android-sample", 2, 8000);
        (fs::read(path).unwrap(), dir)
    };
    let (bytes, _first) = build("fixture-v2-a");
    let (again, _second) = build("fixture-v2-b");
    assert_eq!(bytes, again, "the pack builder must be deterministic");
    if std::env::var_os("WPACK_WRITE_FIXTURE").is_some() {
        fs::write(android_fixture_v2_path(), &bytes).unwrap();
    }
    assert_eq!(fs::read(android_fixture_v2_path()).unwrap(), bytes);
    // It is a different pack of the same lineage as the first fixture.
    assert_ne!(bytes, fs::read(android_fixture_path()).unwrap());
}

fn android_long_passage_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic/wpack/android-long-passage.wpack")
}

/// REM-015.5: one article whose only passage is longer than the request
/// review shows, for the instrumented full-text review test. The same text is
/// in `ChatReviewFullTextUiTest`. Regenerate like the first fixture.
#[test]
fn committed_android_long_passage_fixture_matches_the_builder() {
    const TEXT: &str = concat!(
        "A quern is a hand mill made of two stones, used to grind grain into flour. ",
        "The lower stone stays still while the upper stone is turned or pushed over it. ",
        "Grain is fed in a little at a time through a hole or along the edge, and the flour ",
        "gathers around the rim, where it is swept up and sieved before baking. ",
        "Quernstones were often cut from coarse rock such as gritstone or basalt, ",
        "because a rough surface keeps its bite as it wears down."
    );
    assert!(TEXT.chars().count() > 280);
    let build = |name: &str| {
        let dir = test_dir(name);
        let path = build_pack_of(
            &dir.0,
            "android-long-passage",
            vec![article(7, "Quern", TEXT)],
        );
        (fs::read(path).unwrap(), dir)
    };
    let (bytes, _first) = build("fixture-long-a");
    let (again, _second) = build("fixture-long-b");
    assert_eq!(bytes, again, "the pack builder must be deterministic");
    if std::env::var_os("WPACK_WRITE_FIXTURE").is_some() {
        fs::write(android_long_passage_path(), &bytes).unwrap();
    }
    assert_eq!(fs::read(android_long_passage_path()).unwrap(), bytes);
}

mod streamed {
    use super::*;
    use std::sync::{Arc, Mutex};
    use wiki_ffi::android::{InstallReviewer, PackReview, PackSource};

    /// In-memory stand-in for an Android document-picker stream.
    struct BytesSource {
        bytes: Vec<u8>,
        position: Mutex<usize>,
        overrun: bool,
        calls: Mutex<usize>,
    }

    impl BytesSource {
        fn new(bytes: Vec<u8>) -> Arc<Self> {
            Arc::new(Self {
                bytes,
                position: Mutex::new(0),
                overrun: false,
                calls: Mutex::new(0),
            })
        }
    }

    impl PackSource for BytesSource {
        fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError> {
            *self.calls.lock().unwrap() += 1;
            let mut position = self.position.lock().unwrap();
            let end = (*position + max_bytes as usize).min(self.bytes.len());
            let mut chunk = self.bytes[*position..end].to_vec();
            *position = end;
            if self.overrun {
                // A broken source: always one byte more than asked for.
                chunk.resize(max_bytes as usize + 1, 0);
            }
            Ok(chunk)
        }
    }

    struct Reviewer {
        approve: bool,
        seen: Mutex<Vec<PackReview>>,
    }

    impl Reviewer {
        fn new(approve: bool) -> Arc<Self> {
            Arc::new(Self {
                approve,
                seen: Mutex::new(Vec::new()),
            })
        }
    }

    impl InstallReviewer for Reviewer {
        fn approve(&self, review: PackReview) -> bool {
            self.seen.lock().unwrap().push(review);
            self.approve
        }
    }

    /// Each read crosses into the app (on Android, a JNA callback and a
    /// read from the document provider), so the install reads in large
    /// blocks however small the verifier's own reads are. Found on the A54,
    /// 2026-12-07: a 141 MB pack from the microSD card took about 4 minutes.
    #[test]
    fn a_streamed_import_reads_the_source_in_large_blocks() {
        let dir = test_dir("stream-blocks");
        let bytes = fs::read(build_pack(&dir.0, "moon-pack")).unwrap();
        let library = library(&dir.0);
        let source = BytesSource::new(bytes.clone());
        library
            .install_pack_stream(source.clone(), Reviewer::new(true), 1 << 30)
            .unwrap();
        let calls = *source.calls.lock().unwrap();
        let blocks = bytes.len().div_ceil(1 << 20);
        assert!(
            calls <= blocks + 2,
            "{calls} reads for {} bytes",
            bytes.len()
        );
    }

    /// A folder import skips an installed pack from its header alone; a
    /// single import still verifies it in full and reports the verdict.
    #[test]
    fn a_batch_import_skips_an_installed_pack_without_verifying_it_again() {
        let dir = test_dir("stream-new");
        let bytes = fs::read(build_pack(&dir.0, "moon-pack")).unwrap();
        let library = library(&dir.0);
        assert!(!library
            .pack_is_installed(BytesSource::new(bytes.clone()), 1 << 30)
            .unwrap());
        let fresh = Reviewer::new(true);
        library
            .install_pack_stream(BytesSource::new(bytes.clone()), fresh.clone(), 1 << 30)
            .unwrap();
        assert_eq!(fresh.seen.lock().unwrap().len(), 1);

        // A damaged copy of the installed pack (same header): a single
        // import says it is installed, without reading its content.
        let mut damaged = bytes.clone();
        let last = damaged.len() - 1;
        damaged[last] ^= 0x01;
        assert_eq!(
            library.install_pack_stream(
                BytesSource::new(damaged.clone()),
                Reviewer::new(true),
                1 << 30
            ),
            Err(LibraryError::AlreadyInstalled)
        );
        // Its header names the installed pack: skipped, nothing read on.
        let source = BytesSource::new(damaged);
        assert!(library.pack_is_installed(source.clone(), 1 << 30).unwrap());
        assert_eq!(*source.calls.lock().unwrap(), 1);
        assert_eq!(library.list_packs().unwrap().len(), 1);
    }

    #[test]
    fn streamed_import_reviews_then_installs_and_dedups() {
        let dir = test_dir("stream");
        let bytes = fs::read(build_pack(&dir.0, "moon-pack")).unwrap();
        let library = library(&dir.0);

        let declined = Reviewer::new(false);
        assert_eq!(
            library.install_pack_stream(BytesSource::new(bytes.clone()), declined.clone(), 1 << 30),
            Err(LibraryError::ConfirmationRequired)
        );
        let review = declined.seen.lock().unwrap()[0].clone();
        assert_eq!(review.pack_id, "moon-pack");
        assert_eq!(review.kind, PackKind::Articles);
        assert_eq!(review.trust, PackTrust::CustomIntegrityVerified);
        assert_eq!(review.trust_label, "Custom — integrity verified");
        assert_eq!(review.articles, 2);
        assert!(library.list_packs().unwrap().is_empty());

        let approved = Reviewer::new(true);
        let installed = library
            .install_pack_stream(BytesSource::new(bytes.clone()), approved, 1 << 30)
            .unwrap();
        assert_eq!(installed.trust_label, "Custom — integrity verified");
        // Importing the same pack again never duplicates it.
        let again = Reviewer::new(true);
        assert_eq!(
            library.install_pack_stream(BytesSource::new(bytes), again.clone(), 1 << 30),
            Err(LibraryError::AlreadyInstalled)
        );
        assert_eq!(library.list_packs().unwrap().len(), 1);
    }

    /// Approves only the pack with the identity the user reviewed.
    struct SameIdentity(String);

    impl InstallReviewer for SameIdentity {
        fn approve(&self, review: PackReview) -> bool {
            review.digest == self.0
        }
    }

    #[test]
    fn a_two_pass_install_refuses_a_pack_other_than_the_reviewed_one() {
        let dir = test_dir("swap");
        // Same article count and size class; the content (revisions) differs.
        let reviewed_bytes = fs::read(build_pack_at(&dir.0, "moon-pack", 7000)).unwrap();
        let swapped_bytes = fs::read(build_pack_at(&dir.0, "moon-pack-b", 8000)).unwrap();
        let library = library(&dir.0);

        let review = Reviewer::new(false);
        let _ = library.install_pack_stream(
            BytesSource::new(reviewed_bytes.clone()),
            review.clone(),
            1 << 30,
        );
        let reviewed = review.seen.lock().unwrap()[0].clone();
        assert_eq!(reviewed.digest.len(), 64);

        let other = Reviewer::new(false);
        let _ = library.install_pack_stream(
            BytesSource::new(swapped_bytes.clone()),
            other.clone(),
            1 << 30,
        );
        assert_ne!(other.seen.lock().unwrap()[0].digest, reviewed.digest);

        // The file at the reviewed path was replaced: nothing is installed.
        assert_eq!(
            library.install_pack_stream(
                BytesSource::new(swapped_bytes),
                Arc::new(SameIdentity(reviewed.digest.clone())),
                1 << 30
            ),
            Err(LibraryError::ConfirmationRequired)
        );
        assert!(library.list_packs().unwrap().is_empty());
        // The reviewed pack itself installs.
        library
            .install_pack_stream(
                BytesSource::new(reviewed_bytes),
                Arc::new(SameIdentity(reviewed.digest)),
                1 << 30,
            )
            .unwrap();
        assert_eq!(library.list_packs().unwrap().len(), 1);
    }

    #[test]
    fn tampered_truncated_or_overrunning_streams_are_rejected() {
        let dir = test_dir("tamper");
        let bytes = fs::read(build_pack(&dir.0, "moon-pack")).unwrap();
        let library = library(&dir.0);
        let mut tampered = bytes.clone();
        let middle = tampered.len() / 2;
        tampered[middle] ^= 0x01;
        for (label, source) in [
            ("tampered", BytesSource::new(tampered)),
            (
                "truncated",
                BytesSource::new(bytes[..bytes.len() - 7].to_vec()),
            ),
            (
                "overrun",
                Arc::new(BytesSource {
                    bytes: bytes.clone(),
                    position: Mutex::new(0),
                    overrun: true,
                    calls: Mutex::new(0),
                }),
            ),
        ] {
            let reviewer = Reviewer::new(true);
            let result = library.install_pack_stream(source, reviewer.clone(), 1 << 30);
            assert!(
                matches!(
                    result,
                    Err(LibraryError::VerificationFailed
                        | LibraryError::Storage { .. }
                        | LibraryError::SourceFailed)
                ),
                "{label}: {result:?}"
            );
            // The header is reviewed before any content is read, so a
            // pack damaged after its header may have been shown; it is
            // still never installed.
            assert!(
                reviewer.seen.lock().unwrap().len() <= 1,
                "{label}: reviewed once at most"
            );
        }
        // A spool budget smaller than the pack is refused.
        assert!(library
            .install_pack_stream(BytesSource::new(bytes), Reviewer::new(true), 100)
            .is_err());
        assert_eq!(
            library.install_pack_stream(BytesSource::new(vec![]), Reviewer::new(true), 0),
            Err(LibraryError::InvalidInput)
        );
        assert!(library.list_packs().unwrap().is_empty());
    }

    #[test]
    fn packs_are_listed_and_removed_by_digest() {
        let dir = test_dir("manage");
        let library = library(&dir.0);
        let mut digests = Vec::new();
        for id in ["moon-pack", "tide-pack"] {
            let bytes = fs::read(build_pack(&dir.0, id)).unwrap();
            digests.push(
                library
                    .install_pack_stream(BytesSource::new(bytes), Reviewer::new(true), 1 << 30)
                    .unwrap()
                    .digest,
            );
        }
        let listed = library.list_packs().unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|p| p.pack_id.as_str())
                .collect::<Vec<_>>(),
            ["moon-pack", "tide-pack"]
        );
        library.remove_pack(digests[1].clone()).unwrap();
        assert_eq!(
            library.remove_pack(digests[1].clone()),
            Err(LibraryError::NotInstalled)
        );
        assert_eq!(
            library.remove_pack("tide-pack".into()),
            Err(LibraryError::InvalidInput)
        );
        assert_eq!(library.list_packs().unwrap().len(), 1);
        // The remaining pack still searches; both held the same pages, so
        // nothing was lost.
        assert_eq!(library.search("moon".into(), 5).unwrap().len(), 2);
        library.remove_pack(digests[0].clone()).unwrap();
        assert!(library.search("moon".into(), 5).unwrap().is_empty());
    }
}

/// Android app directories live under /data/user/0, a symlink to /data/data.
#[cfg(unix)]
#[test]
fn library_opens_through_a_symlinked_app_directory() {
    let dir = test_dir("symlink");
    let real = dir.0.join("data");
    fs::create_dir_all(real.join("app/files")).unwrap();
    let user0 = dir.0.join("user0");
    std::os::unix::fs::symlink(&real, &user0).unwrap();
    let through_link = user0.join("app/files/offline-library");
    let library = OfflineLibrary::new(through_link.to_string_lossy().into_owned()).unwrap();
    let pack = build_pack(&dir.0, "moon-pack");
    let digest = install(&library, &pack).unwrap().digest;
    assert_eq!(library.search("moon".into(), 5).unwrap().len(), 2);
    assert!(real
        .join("app/files/offline-library/library/packs")
        .join(format!("{digest}.wpack"))
        .is_file());
}

/// AI-003: hosted article chat over an installed pack, without network I/O.
mod hosted_chat {
    use super::*;
    use std::sync::Arc;
    use wiki_ffi::android::{
        ArticleChat, ChatError, ChatHistory, ChatPassage, ChatTurn, HostedAiProvider,
        HostedChatRequest, SavedAnswerPart,
    };
    use wiki_store::user_state::UserState;

    const KEY: &str = "sk-ant-host-test-secret";
    const TIDE_REVISION: u64 = 7002;

    fn active_library(dir: &Path) -> Arc<OfflineLibrary> {
        let pack = build_pack(dir, "moon-pack");
        let library = library(dir);
        install(&library, &pack).unwrap();
        library
    }

    fn request(page_id: u64, question: &str, thread_id: Option<i64>) -> HostedChatRequest {
        HostedChatRequest {
            project: "enwiki".into(),
            page_id,
            question: question.into(),
            provider: HostedAiProvider::Anthropic,
            model: "claude-haiku-5-5".into(),
            thread_id,
            selection: None,
            compact_history: false,
        }
    }

    fn prepare(
        library: &OfflineLibrary,
        page_id: u64,
        question: &str,
    ) -> Result<Arc<ArticleChat>, ChatError> {
        library.prepare_hosted_chat(request(page_id, question, None), KEY.into(), None)
    }

    fn history(dir: &Path) -> Arc<ChatHistory> {
        ChatHistory::new(dir.join("chat").to_string_lossy().into_owned()).unwrap()
    }

    /// Save one supported exchange about the Tide article directly in the
    /// store, citing `passage`, and return its thread.
    fn seed_thread(dir: &Path, passage: &ChatPassage) -> i64 {
        let mut state = UserState::open(&dir.join("chat").join("chat-history.sqlite")).unwrap();
        let generation = state.personal_generation().unwrap();
        let key = ArticleKey {
            project: "enwiki".into(),
            page_id: 2,
        };
        let citation = wiki_search::saved_citation::SavedCitation::from_evidence(
            &key,
            &wiki_search::EvidenceHit {
                block_id: passage.block_id.clone(),
                revision_id: TIDE_REVISION,
                heading_path: passage.heading_path.clone(),
                excerpt: passage.excerpt.clone(),
                score: 0,
            },
            Some("moon-pack"),
        )
        .unwrap()
        .to_stored();
        let (thread, _, _) = state
            .save_cited_chat_exchange_for_generation(
                generation,
                &key,
                TIDE_REVISION,
                None,
                "What do tides follow?",
                &format!("The Moon. [[cite:{}]]", passage.block_id),
                &[citation],
            )
            .unwrap()
            .unwrap();
        thread
    }

    #[test]
    fn a_preview_discloses_passages_host_and_model_and_needs_consent() {
        let dir = test_dir("chat-preview");
        let library = active_library(&dir.0);
        let chat = prepare(&library, 2, "What do tides follow?").unwrap();
        assert_eq!(chat.destination(), "api.anthropic.com");
        assert_eq!(chat.model(), "claude-haiku-5-5");
        assert_eq!(chat.article_title(), "Tide");
        assert_eq!(chat.prior_turns(), Vec::<ChatTurn>::new());
        let passages = chat.passages();
        assert!(passages
            .iter()
            .any(|passage| passage.excerpt.contains("Tides follow the Moon's gravity.")));
        assert!(passages
            .iter()
            .all(|passage| passage.block_id.starts_with("wkb:enwiki:2:")));
        assert_eq!(chat.send(false, None), Err(ChatError::ConsentRequired));
    }

    #[test]
    fn cancellation_before_sending_never_connects_and_a_preview_is_single_use() {
        let dir = test_dir("chat-cancel");
        let library = active_library(&dir.0);
        let history = history(&dir.0);
        let chat = library
            .prepare_hosted_chat(
                request(1, "What does the Moon orbit?", None),
                KEY.into(),
                Some(history.clone()),
            )
            .unwrap();
        chat.cancel();
        assert_eq!(chat.send(true, None), Err(ChatError::Cancelled));
        assert_eq!(chat.send(true, None), Err(ChatError::AlreadySent));
        // Nothing was saved for the cancelled question.
        assert_eq!(
            history.threads("enwiki".into(), 1, 7001).unwrap(),
            Vec::<i64>::new()
        );
    }

    #[test]
    fn bad_inputs_and_missing_articles_fail_before_any_request() {
        let dir = test_dir("chat-inputs");
        let inactive = library(&dir.0.join("empty"));
        assert_eq!(
            prepare(&inactive, 1, "What does the Moon orbit?").err(),
            Some(ChatError::NotInstalled)
        );
        let library = active_library(&dir.0);
        assert_eq!(
            prepare(&library, 99, "What does the Moon orbit?").err(),
            Some(ChatError::NotInstalled)
        );
        assert_eq!(
            prepare(&library, 1, "   ").err(),
            Some(ChatError::InvalidInput)
        );
        assert_eq!(
            prepare(&library, 1, &"q".repeat(4096)).err(),
            Some(ChatError::InvalidInput)
        );
        assert_eq!(
            prepare(&library, 1, "zebra xylophone quantum").err(),
            Some(ChatError::NoEvidence)
        );
        let bad_key = library.prepare_hosted_chat(
            request(1, "What does the Moon orbit?", None),
            "bad key".into(),
            None,
        );
        assert_eq!(bad_key.err(), Some(ChatError::InvalidKey));
        let mut bad_model = request(1, "What does the Moon orbit?", None);
        bad_model.model = "two words".into();
        assert_eq!(
            library
                .prepare_hosted_chat(bad_model, KEY.into(), None)
                .err(),
            Some(ChatError::InvalidInput)
        );
        // A thread can only be continued with chat history.
        assert_eq!(
            library
                .prepare_hosted_chat(
                    request(1, "What does the Moon orbit?", Some(1)),
                    KEY.into(),
                    None
                )
                .err(),
            Some(ChatError::InvalidInput)
        );
    }

    #[test]
    fn saved_threads_are_listed_read_with_their_evidence_and_continued() {
        let dir = test_dir("chat-history");
        let library = active_library(&dir.0);
        let history = history(&dir.0);
        let passage = prepare(&library, 2, "What do tides follow?")
            .unwrap()
            .passages()[0]
            .clone();
        let thread = seed_thread(&dir.0, &passage);

        assert_eq!(
            history.threads("enwiki".into(), 2, TIDE_REVISION).unwrap(),
            vec![thread]
        );
        assert_eq!(
            history.threads("enwiki".into(), 2, 1).unwrap(),
            Vec::<i64>::new()
        );
        let exchanges = history
            .exchanges("enwiki".into(), 2, TIDE_REVISION, thread)
            .unwrap();
        assert_eq!(exchanges.len(), 1);
        assert_eq!(exchanges[0].question, "What do tides follow?");
        assert_eq!(
            exchanges[0].answer,
            vec![
                SavedAnswerPart::Text {
                    text: "The Moon. ".into()
                },
                SavedAnswerPart::Citation {
                    block_id: passage.block_id.clone(),
                    passage: Some(passage.clone()),
                },
            ]
        );

        // A follow-up resends the thread's turns, disclosed without markers.
        let follow_up = library
            .prepare_hosted_chat(
                request(2, "Why do tides follow the Moon?", Some(thread)),
                KEY.into(),
                Some(history.clone()),
            )
            .unwrap();
        assert_eq!(
            follow_up.prior_turns(),
            vec![ChatTurn {
                question: "What do tides follow?".into(),
                answer: "The Moon.".into(),
            }]
        );

        // A thread of another article cannot be continued here.
        assert_eq!(
            library
                .prepare_hosted_chat(
                    request(1, "What does the Moon orbit?", Some(thread)),
                    KEY.into(),
                    Some(history.clone()),
                )
                .err(),
            Some(ChatError::InvalidInput)
        );

        // Clearing history makes the prepared follow-up unsaveable, and it
        // is refused before any connection.
        history.clear_all().unwrap();
        assert_eq!(follow_up.send(true, None), Err(ChatError::PreviewChanged));
        assert_eq!(
            history.threads("enwiki".into(), 2, TIDE_REVISION).unwrap(),
            Vec::<i64>::new()
        );
    }

    #[test]
    fn a_thread_can_be_deleted() {
        let dir = test_dir("chat-delete");
        let library = active_library(&dir.0);
        let history = history(&dir.0);
        let passage = prepare(&library, 2, "What do tides follow?")
            .unwrap()
            .passages()[0]
            .clone();
        let thread = seed_thread(&dir.0, &passage);
        assert!(history
            .delete_thread("enwiki".into(), 2, TIDE_REVISION, thread)
            .unwrap());
        assert!(!history
            .delete_thread("enwiki".into(), 2, TIDE_REVISION, thread)
            .unwrap());
        assert_eq!(
            history.threads("enwiki".into(), 2, TIDE_REVISION).unwrap(),
            Vec::<i64>::new()
        );
        assert_eq!(
            ChatHistory::new("relative/path".into()).err(),
            Some(ChatError::InvalidInput)
        );
    }
}

/// MOB-002: reader documents for the article WebView.
mod reader {
    use super::*;

    fn active_library(dir: &Path) -> std::sync::Arc<OfflineLibrary> {
        let pack = build_pack(dir, "moon-pack");
        let library = library(dir);
        install(&library, &pack).unwrap();
        library
    }

    #[test]
    fn pages_open_by_id_as_locked_down_themed_documents() {
        let dir = test_dir("reader-page");
        let library = active_library(&dir.0);
        let page = library
            .open_reader_page("enwiki".into(), 2, false)
            .unwrap()
            .unwrap();
        assert_eq!(page.title, "Tide");
        assert_eq!(page.revision_id, 7002);
        assert_eq!(page.base_url, "https://foundation.invalid/wiki/Tide");
        assert!(page.document.starts_with("<!doctype html>"));
        assert!(page
            .document
            .contains("<a href=\"https://foundation.invalid/wiki/Moon\" rel=\"noopener noreferrer nofollow\">Moon</a>"));
        assert!(page
            .document
            .contains("href=\"https://en.wikipedia.org/wiki/Tide\""));
        assert!(page.document.contains("default-src 'none'"));
        assert!(!page.document.contains("class=\"dark\""));
        let dark = library
            .open_reader_page("enwiki".into(), 2, true)
            .unwrap()
            .unwrap();
        assert!(dark.document.contains("class=\"dark\""));
        assert_eq!(
            library.open_reader_page("enwiki".into(), 99, false),
            Ok(None)
        );
    }

    #[test]
    fn a_citation_opens_its_exact_revision_with_the_passage_highlighted() {
        let dir = test_dir("reader-citation");
        let library = active_library(&dir.0);
        let key = ArticleKey {
            project: "enwiki".into(),
            page_id: 2,
        };
        let block = key.block_id(7002, &[], 0);
        let cited = library
            .open_reader_citation("enwiki".into(), 2, 7002, block.clone(), false)
            .unwrap()
            .unwrap();
        assert!(cited.located);
        assert_eq!(cited.fragment, "foundation-cited");
        assert_eq!(cited.page.base_url, "https://foundation.invalid/wiki/Tide");
        assert!(cited.page.document.contains(
            "<div id=\"foundation-cited\" class=\"foundation-cited\"><p>Tides follow the"
        ));
        // A different revision, a foreign block or a missing page is refused.
        for (page, revision, block) in [
            (2, 7001, block.clone()),
            (2, 7002, key.block_id(7002, &[3], 0)),
            (99, 7099, block.clone()),
        ] {
            assert_eq!(
                library.open_reader_citation("enwiki".into(), page, revision, block, false),
                Ok(None)
            );
        }
        assert_eq!(
            library.open_reader_citation("enwiki".into(), 2, 7002, String::new(), false),
            Err(LibraryError::InvalidInput)
        );
    }

    #[test]
    fn in_app_links_resolve_titles_within_the_pack() {
        let dir = test_dir("reader-title");
        let library = active_library(&dir.0);
        let moon = library
            .open_reader_title("enwiki".into(), "Moon".into(), false)
            .unwrap()
            .unwrap();
        assert_eq!(moon.page_id, 1);
        // Wikipedia folds only the first letter; links use underscores.
        let tide = library
            .open_reader_title("enwiki".into(), "tide".into(), false)
            .unwrap()
            .unwrap();
        assert_eq!(tide.page_id, 2);
        assert_eq!(
            library.open_reader_title("enwiki".into(), "Not_in_pack".into(), false),
            Ok(None)
        );
        for bad in ["", "   ", "a\u{0}b"] {
            assert_eq!(
                library.open_reader_title("enwiki".into(), bad.into(), false),
                Err(LibraryError::InvalidInput),
                "{bad:?}"
            );
        }
        // An empty library has no such article: not found, not an error.
        let empty = super::library(&dir.0.join("empty"));
        assert_eq!(
            empty.open_reader_title("enwiki".into(), "Moon".into(), false),
            Ok(None)
        );
    }
}

/// MOB-003: local (Ollama) article chat with a reader selection and progress.
mod local_chat {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use wiki_ffi::android::{
        discover_local_ai, ChatAnswer, ChatAnswerPart, ChatError, ChatLocality, ChatProgress,
        ChatProgressUpdate, LocalAiError, LocalAiProtocol, LocalChatRequest,
    };

    fn active_library(dir: &Path) -> Arc<OfflineLibrary> {
        let pack = build_pack(dir, "moon-pack");
        let library = library(dir);
        install(&library, &pack).unwrap();
        library
    }

    /// Read one HTTP request (headers and Content-Length body).
    fn read_request(socket: &mut std::net::TcpStream) -> String {
        let mut data = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = socket.read(&mut buf).unwrap();
            data.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&data).into_owned();
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text[..end]
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .map_or(0, |value| value.trim().parse::<usize>().unwrap());
                if data.len() >= end + 4 + length || n == 0 {
                    return text;
                }
            }
            if n == 0 {
                return text;
            }
        }
    }

    /// A fake Ollama: answers the model list, then one streamed chat reply.
    fn fake_ollama(reply: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let handle = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            assert!(read_request(&mut socket).starts_with("GET /api/tags "));
            let body = r#"{"models":[{"name":"qwen2.5:3b"}]}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            drop(socket);
            let (mut socket, _) = listener.accept().unwrap();
            let request = read_request(&mut socket);
            let mut sse = String::new();
            for piece in reply.split_inclusive(' ') {
                // Test replies contain no quotes or backslashes.
                let content = format!("\"{piece}\"");
                sse.push_str(&format!(
                    "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":{content}}},\"finish_reason\":null}}]}}\n\n"
                ));
            }
            sse.push_str("data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n");
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{sse}",
                sse.len()
            )
            .unwrap();
            request
        });
        (endpoint, handle)
    }

    #[derive(Default)]
    struct Recorder(Mutex<Vec<ChatProgressUpdate>>);

    impl ChatProgress for Recorder {
        fn on_progress(&self, update: ChatProgressUpdate) {
            self.0.lock().unwrap().push(update);
        }
    }

    #[test]
    fn a_selection_is_sent_to_the_local_model_and_progress_is_reported() {
        let dir = test_dir("local-chat");
        let library = active_library(&dir.0);
        let lead = ArticleKey {
            project: "enwiki".into(),
            page_id: 2,
        }
        .block_id(7002, &[], 0);
        let reply: &'static str =
            Box::leak(format!("Tides follow the Moon's pull. [[cite:{lead}]]").into_boxed_str());
        let (endpoint, server) = fake_ollama(reply);
        let local = discover_local_ai(LocalAiProtocol::Ollama, format!("{endpoint}/")).unwrap();
        assert_eq!(local.models(), vec!["qwen2.5:3b".to_owned()]);
        assert_eq!(local.locality(), ChatLocality::ThisDevice);
        let chat = library
            .prepare_local_chat(
                LocalChatRequest {
                    project: "enwiki".into(),
                    page_id: 2,
                    question: "What does this mean?".into(),
                    server: local.clone(),
                    model: "qwen2.5:3b".into(),
                    thread_id: None,
                    // As rendered and selected in the reader.
                    selection: Some("follow the Moon's\n gravity".into()),
                    compact_history: false,
                },
                None,
            )
            .unwrap();
        assert_eq!(chat.destination(), endpoint);
        assert_eq!(chat.locality(), ChatLocality::ThisDevice);
        assert_eq!(chat.selected_passage().unwrap().block_id, lead);
        assert!(chat.prompt_chars() > 50);
        assert_eq!(chat.max_output_tokens(), 1024);
        let progress = Arc::new(Recorder::default());
        let reply = chat.send(true, Some(progress.clone())).unwrap();
        let ChatAnswer::Supported { parts } = reply.answer else {
            panic!("expected a supported answer");
        };
        assert!(parts.iter().any(|part| matches!(
            part,
            ChatAnswerPart::Citation { passage } if passage.block_id == lead
        )));
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions "));
        assert!(request.contains("\\nPassage [1]\\n"));
        let updates = progress.0.lock().unwrap().clone();
        assert_eq!(updates.first().unwrap().output_chars, 0);
        assert!(updates.first().unwrap().first_output_ms.is_none());
        let last = updates.last().unwrap();
        assert!(last.finished);
        assert_eq!(last.output_chars, reply_len(&lead));
        assert!(last.first_output_ms.is_some());
        assert!(updates
            .windows(2)
            .all(|pair| pair[0].output_chars <= pair[1].output_chars));
        // The unchecked draft shows the text, never the evidence ID.
        assert_eq!(updates.first().unwrap().draft, "");
        assert_eq!(last.draft, "Tides follow the Moon's pull. [\u{2026}]");
        assert!(updates.iter().all(|update| !update.draft.contains("cite")));
    }

    /// A fake Ollama that lists its model, then streams `replies` in turn,
    /// one per chat request; returns the chat requests.
    fn fake_ollama_replies(replies: Vec<String>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let handle = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            assert!(read_request(&mut socket).starts_with("GET /api/tags "));
            let body = r#"{"models":[{"name":"qwen2.5:3b"}]}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            drop(socket);
            let mut requests = Vec::new();
            for reply in replies {
                let (mut socket, _) = listener.accept().unwrap();
                requests.push(read_request(&mut socket));
                let content = serde_json::to_string(&reply).unwrap();
                let sse = format!(
                    "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":{content}}},\"finish_reason\":null}}]}}\n\ndata: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n"
                );
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{sse}",
                    sse.len()
                )
                .unwrap();
            }
            requests
        });
        (endpoint, handle)
    }

    #[test]
    fn earlier_exchanges_that_overflow_a_local_window_are_summarised_saved_and_resent() {
        use wiki_ffi::android::ChatHistory;
        let dir = test_dir("local-chat-summary");
        let library = active_library(&dir.0);
        let key = ArticleKey {
            project: "enwiki".into(),
            page_id: 2,
        };
        let lead = key.block_id(7002, &[], 0);
        // A thread whose answers together far exceed a 4096-token window.
        let database = dir.0.join("user-state.sqlite");
        let mut state = wiki_store::user_state::UserState::open(&database).unwrap();
        let generation = state.personal_generation().unwrap();
        let thread = state
            .create_chat_thread_for_generation(generation, &key, 7002)
            .unwrap()
            .unwrap();
        for index in 0..6 {
            state
                .append_chat_exchange_for_generation(
                    generation,
                    &key,
                    7002,
                    thread,
                    &format!("Old question {index}?"),
                    &"The tide rises and falls. ".repeat(110),
                )
                .unwrap()
                .unwrap();
        }
        drop(state);
        let history = ChatHistory::open_database(database.clone()).unwrap();
        let summary = "They asked six times how the tide rises and falls.".to_owned();
        let answer = format!("Tides follow the Moon. [[cite:{lead}]]");
        let (endpoint, server) = fake_ollama_replies(vec![summary.clone(), answer]);
        let local = discover_local_ai(LocalAiProtocol::Ollama, endpoint).unwrap();
        let ask = |question: &str, compact_history: bool| {
            library.prepare_local_chat(
                LocalChatRequest {
                    project: "enwiki".into(),
                    page_id: 2,
                    question: question.into(),
                    server: local.clone(),
                    model: "qwen2.5:3b".into(),
                    thread_id: Some(thread),
                    selection: None,
                    compact_history,
                },
                Some(history.clone()),
            )
        };
        let chat = ask("What do tides follow?", false).unwrap();
        let summarised = chat.summarise_turns() as usize;
        let kept = chat.prior_turns();
        assert!(summarised > 0, "nothing planned for a summary");
        assert_eq!(summarised + kept.len(), 6);
        assert_eq!(kept.last().unwrap().question, "Old question 5?");
        assert_eq!(chat.summary(), None);
        // What the summary will be written from is disclosed as well.
        let disclosed = chat.turns_to_summarise();
        assert_eq!(disclosed.len(), summarised);
        assert_eq!(disclosed[0].question, "Old question 0?");
        assert!(!disclosed[0].answer.contains("cite:"));

        let reply = chat.send(true, None).unwrap();
        assert!(matches!(reply.answer, ChatAnswer::Supported { .. }));
        assert_eq!(reply.thread_id, Some(thread));
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        // First the model summarises the oldest exchanges...
        assert!(requests[0].contains("Summarise this conversation"));
        assert!(requests[0].contains("Old question 0?"));
        let last_summarised = format!("Old question {}?", summarised - 1);
        assert!(requests[0].contains(&last_summarised));
        assert!(!requests[0].contains(&format!("Old question {summarised}?")));
        // ...then answers with that summary in their place.
        assert!(requests[1].contains(&summary));
        assert!(!requests[1].contains("Old question 0?"));
        assert!(requests[1].contains("Old question 5?"));
        assert!(requests[1].contains("\\nPassage [1]\\n"));

        // The summary is saved with the thread and sent with later questions.
        let state = wiki_store::user_state::UserState::open(&database).unwrap();
        let saved = state.chat_summary(&key, 7002, thread).unwrap().unwrap();
        assert_eq!(saved.content, summary);
        drop(state);
        let next = ask("Do tides follow the Moon?", false).unwrap();
        assert_eq!(next.summary(), Some(summary));
        assert_eq!(next.summarise_turns(), 0);
        assert_eq!(next.prior_turns().len(), kept.len() + 1);

        // "Summarise earlier chat" summarises all but the newest exchange.
        let compact = ask("Do tides follow the Moon?", true).unwrap();
        assert_eq!(compact.summarise_turns() as usize, kept.len());
        assert_eq!(compact.prior_turns().len(), 1);
        assert_eq!(compact.prior_turns()[0].question, "What do tides follow?");
    }

    fn reply_len(lead: &str) -> u64 {
        format!("Tides follow the Moon's pull. [[cite:{lead}]]")
            .chars()
            .count() as u64
    }

    #[test]
    fn a_selection_outside_one_passage_or_an_unlisted_model_is_refused_before_sending() {
        let dir = test_dir("local-chat-refused");
        let library = active_library(&dir.0);
        let (endpoint, _server) = fake_ollama("unused");
        let local = discover_local_ai(LocalAiProtocol::Ollama, endpoint).unwrap();
        let ask = |selection: Option<&str>, model: &str| {
            library.prepare_local_chat(
                LocalChatRequest {
                    project: "enwiki".into(),
                    page_id: 2,
                    question: "Why?".into(),
                    server: local.clone(),
                    model: model.into(),
                    thread_id: None,
                    selection: selection.map(str::to_owned),
                    compact_history: false,
                },
                None,
            )
        };
        assert_eq!(
            ask(Some("text that is not in the article"), "qwen2.5:3b").err(),
            Some(ChatError::SelectionNotFound)
        );
        assert_eq!(
            ask(Some("Tides"), "other-model").err(),
            Some(ChatError::InvalidInput)
        );
        assert!(ask(Some("Tides"), "qwen2.5:3b").is_ok());
    }

    /// Live check against a real local server (not run by default):
    /// `FOUNDATION_OLLAMA_URL=http://127.0.0.1:11434 FOUNDATION_OLLAMA_MODEL=qwen2.5:3b
    /// cargo test -p wiki-ffi --test android_library local_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a running local model server"]
    fn local_smoke() {
        let (Ok(endpoint), Ok(model)) = (
            std::env::var("FOUNDATION_OLLAMA_URL"),
            std::env::var("FOUNDATION_OLLAMA_MODEL"),
        ) else {
            panic!("set FOUNDATION_OLLAMA_URL and FOUNDATION_OLLAMA_MODEL");
        };
        let dir = test_dir("local-smoke");
        let library = active_library(&dir.0);
        let local = discover_local_ai(LocalAiProtocol::Ollama, endpoint).unwrap();
        let chat = library
            .prepare_local_chat(
                LocalChatRequest {
                    project: "enwiki".into(),
                    page_id: 2,
                    question: "What do tides follow?".into(),
                    server: local,
                    model,
                    thread_id: None,
                    selection: Some("Tides follow".into()),
                    compact_history: false,
                },
                None,
            )
            .unwrap();
        let progress = Arc::new(Recorder::default());
        let started = std::time::Instant::now();
        let reply = chat.send(true, Some(progress.clone()));
        let updates = progress.0.lock().unwrap().clone();
        println!(
            "took {:?}; prompt {} chars; last progress {:?}; reply {reply:?}",
            started.elapsed(),
            chat.prompt_chars(),
            updates.last()
        );
        assert!(updates.last().is_some_and(|update| update.finished));
        reply.unwrap();
    }

    #[test]
    fn only_private_or_loopback_http_servers_can_be_discovered() {
        for endpoint in [
            "https://127.0.0.1:11434",
            "http://example.com:11434",
            "http://8.8.8.8:11434",
            "ftp://10.0.2.2",
            "",
        ] {
            assert_eq!(
                discover_local_ai(LocalAiProtocol::Ollama, endpoint.into()).err(),
                Some(LocalAiError::InvalidEndpoint),
                "{endpoint}"
            );
        }
    }
}

/// MOB-004: Android bookmarks and opt-in history in the user-state database.
mod reader_state {
    use super::*;
    use wiki_ffi::android::ChatHistory;
    use wiki_ffi::reader_state::{ReaderState, ReaderStateError};

    fn setup(
        label: &str,
    ) -> (
        TestDir,
        std::sync::Arc<OfflineLibrary>,
        std::sync::Arc<ReaderState>,
    ) {
        let dir = test_dir(label);
        let pack = build_pack(&dir.0, "moon-pack");
        let library = library(&dir.0);
        install(&library, &pack).unwrap();
        let state = ReaderState::new(dir.0.join("state").to_string_lossy().into_owned()).unwrap();
        (dir, library, state)
    }

    #[test]
    fn bookmarks_toggle_and_list_with_titles_from_the_active_pack() {
        let (_dir, library, state) = setup("bookmarks");
        assert!(!state.is_bookmarked("enwiki".into(), 2).unwrap());
        assert!(state
            .toggle_bookmark("enwiki".into(), 2, 7002, None)
            .unwrap());
        assert!(state.is_bookmarked("enwiki".into(), 2).unwrap());
        // A page the active pack does not have has no pack title; one read
        // live keeps the title it was saved with (MOB-004).
        assert!(state
            .toggle_bookmark("enwiki".into(), 99, 7099, Some("Live page".into()))
            .unwrap());
        let saved = state.saved_content(Some(library.clone())).unwrap();
        let titles: Vec<_> = saved
            .bookmarks
            .iter()
            .map(|page| (page.page_id, page.revision_id, page.title.clone()))
            .collect();
        assert_eq!(
            titles,
            vec![(2, 7002, Some("Tide".to_owned())), (99, 7099, None)]
        );
        let live: Vec<_> = saved
            .bookmarks
            .iter()
            .map(|page| page.live_title.clone())
            .collect();
        assert_eq!(live, vec![None, Some("Live page".to_owned())]);
        assert_eq!(
            state.toggle_bookmark("enwiki".into(), 98, 7098, Some(String::new())),
            Err(ReaderStateError::InvalidInput)
        );
        assert!(saved.bookmarks.iter().all(|page| page.visited_at.is_none()));
        // New bookmarks carry the time they were saved (a real, recent one).
        assert!(saved
            .bookmarks
            .iter()
            .all(|page| page.saved_at.is_some_and(|time| time > 1_700_000_000)));
        assert!(!state
            .toggle_bookmark("enwiki".into(), 2, 7002, None)
            .unwrap());
        assert!(state.remove_bookmark("enwiki".into(), 99).unwrap());
        assert!(!state.remove_bookmark("enwiki".into(), 99).unwrap());
        assert!(state.saved_content(None).unwrap().bookmarks.is_empty());
        // Bookmarks survive reopening the database.
        state
            .toggle_bookmark("enwiki".into(), 1, 7001, None)
            .unwrap();
        let dir = _dir.0.join("state").to_string_lossy().into_owned();
        let reopened = ReaderState::new(dir).unwrap();
        assert!(reopened.is_bookmarked("enwiki".into(), 1).unwrap());
    }

    #[test]
    fn visits_are_recorded_only_with_history_on_and_can_be_cleared() {
        let (_dir, library, state) = setup("history");
        assert!(!state.saved_content(None).unwrap().history_enabled);
        assert!(!state.record_visit("enwiki".into(), 2, 7002, None).unwrap());
        state.set_history_enabled(true).unwrap();
        assert!(state.record_visit("enwiki".into(), 2, 7002, None).unwrap());
        assert!(state.record_visit("enwiki".into(), 1, 7001, None).unwrap());
        assert!(state
            .record_visit(
                "enwiki".into(),
                19331,
                1388389273,
                Some("Moon (live)".into())
            )
            .unwrap());
        let saved = state.saved_content(Some(library)).unwrap();
        assert!(saved.history_enabled);
        assert_eq!(saved.history.len(), 3);
        assert_eq!(saved.history[0].live_title.as_deref(), Some("Moon (live)"));
        assert_eq!(saved.history[0].title, None);
        assert!(saved
            .history
            .iter()
            .all(|page| page.visited_at.unwrap() > 0));
        assert!(saved.history.iter().all(|page| page.saved_at.is_none()));
        assert!(saved
            .history
            .iter()
            .any(|page| page.title.as_deref() == Some("Moon")));
        // Turning history off stops recording but keeps visits until cleared.
        state.set_history_enabled(false).unwrap();
        assert!(!state.record_visit("enwiki".into(), 2, 7002, None).unwrap());
        assert_eq!(state.saved_content(None).unwrap().history.len(), 3);
        assert_eq!(state.clear_history().unwrap(), 3);
        assert!(state.saved_content(None).unwrap().history.is_empty());
    }

    #[test]
    fn positions_are_kept_only_with_history_or_a_bookmark_and_for_the_exact_revision() {
        let (_dir, _library, state) = setup("positions");
        // Neither history nor a bookmark: nothing is kept.
        assert!(!state
            .save_position("enwiki".into(), 1, 7001, 500_000)
            .unwrap());
        assert_eq!(state.position("enwiki".into(), 1, 7001).unwrap(), None);
        // A bookmarked page keeps its place, for that revision only.
        state
            .toggle_bookmark("enwiki".into(), 1, 7001, None)
            .unwrap();
        assert!(state
            .save_position("enwiki".into(), 1, 7001, 500_000)
            .unwrap());
        assert_eq!(
            state.position("enwiki".into(), 1, 7001).unwrap(),
            Some(500_000)
        );
        assert_eq!(state.position("enwiki".into(), 1, 7002).unwrap(), None);
        // Removing the bookmark without history forgets it.
        state
            .toggle_bookmark("enwiki".into(), 1, 7001, None)
            .unwrap();
        assert_eq!(state.position("enwiki".into(), 1, 7001).unwrap(), None);
        // With history on, any page keeps its place until history is cleared,
        // except bookmarked pages.
        state.set_history_enabled(true).unwrap();
        assert!(state
            .save_position("enwiki".into(), 2, 7002, 250_000)
            .unwrap());
        state
            .toggle_bookmark("enwiki".into(), 1, 7001, None)
            .unwrap();
        assert!(state
            .save_position("enwiki".into(), 1, 7001, 750_000)
            .unwrap());
        state.clear_history().unwrap();
        assert_eq!(state.position("enwiki".into(), 2, 7002).unwrap(), None);
        assert_eq!(
            state.position("enwiki".into(), 1, 7001).unwrap(),
            Some(750_000)
        );
        assert_eq!(
            state.save_position("enwiki".into(), 1, 7001, 1_000_001),
            Err(ReaderStateError::InvalidInput)
        );
    }

    #[test]
    fn clearing_chats_and_reading_data_also_clears_bookmarks_and_bad_input_is_refused() {
        let (dir, _library, state) = setup("cleared");
        state
            .toggle_bookmark("enwiki".into(), 2, 7002, None)
            .unwrap();
        // Both objects share one user-state database.
        let chats = ChatHistory::new(dir.0.join("state").to_string_lossy().into_owned()).unwrap();
        chats.clear_all().unwrap();
        assert!(!state.is_bookmarked("enwiki".into(), 2).unwrap());
        for (project, page_id, revision_id) in
            [("", 2, 7002), ("enwiki", 0, 7002), ("enwiki", 2, 0)]
        {
            assert_eq!(
                state.toggle_bookmark(project.into(), page_id, revision_id, None),
                Err(ReaderStateError::InvalidInput)
            );
        }
        assert_eq!(
            state.record_visit("enwiki".into(), 2, u64::MAX, None),
            Err(ReaderStateError::InvalidInput)
        );
        assert!(ReaderState::new("relative/dir".into()).is_err());
    }
}

#[test]
fn trust_statuses_have_distinct_shared_text() {
    let all = [
        PackTrust::VerifiedPublisher,
        PackTrust::CustomIntegrityVerified,
        PackTrust::NotYetChecked,
        PackTrust::VerificationFailed,
    ];
    let labels: std::collections::HashSet<_> = all.iter().map(|t| pack_trust_label(*t)).collect();
    let descriptions: std::collections::HashSet<_> =
        all.iter().map(|t| pack_trust_description(*t)).collect();
    assert_eq!((labels.len(), descriptions.len()), (4, 4));
    assert_eq!(
        pack_trust_label(PackTrust::NotYetChecked),
        "Not yet checked"
    );
    assert_eq!(
        pack_trust_label(PackTrust::VerificationFailed),
        "Verification failed"
    );
}

#[test]
fn no_official_catalog_is_offered_before_a_verified_refresh() {
    let dir = test_dir("official-catalog");
    let library = library(&dir.0);
    assert_eq!(library.official_catalog(), None);
    // A planted, unsigned catalog record is never trusted.
    let record = dir.0.join("library/official-catalog/verified-catalog");
    fs::create_dir_all(record.parent().unwrap()).unwrap();
    fs::write(&record, b"not\na\nsignature\nfile\n{}").unwrap();
    assert_eq!(library.official_catalog(), None);
}

/// A damaged library database fails closed: the library does not open,
/// and the installed pack files are left untouched for a later repair.
#[test]
fn a_damaged_library_database_fails_closed_and_keeps_the_pack_files() {
    let dir = test_dir("index-damaged");
    let pack = build_pack(&dir.0, "moon-pack");
    let digest = {
        let library = library(&dir.0);
        let digest = install(&library, &pack).unwrap().digest;
        assert_eq!(library.search("moon".into(), 10).unwrap().len(), 2);
        digest
    };
    let file = installed_file(&dir.0, &digest);
    let before = fs::read(&file).unwrap();
    let database = dir.0.join("library/library/library.sqlite");
    for side in ["-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{side}", database.display()));
    }
    fs::write(&database, b"corrupted").unwrap();
    assert!(matches!(
        OfflineLibrary::new(dir.0.join("library").to_string_lossy().into_owned()),
        Err(LibraryError::Storage { detail }) if detail.contains("SQLITE_NOTADB")
    ));
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn chat_history_can_use_an_existing_private_user_state_file() {
    use wiki_ffi::android::{ChatError, ChatHistory};
    let dir = test_dir("history-file");
    assert!(matches!(
        ChatHistory::open_database("relative/user-state.sqlite".into()),
        Err(ChatError::InvalidInput)
    ));
    let database = dir.0.join("user-state.sqlite");
    assert!(matches!(
        ChatHistory::open_database(database.clone()),
        Err(ChatError::InvalidInput)
    ));
    // The desktop creates its user state first; chats then share it.
    wiki_store::user_state::UserState::open(&database).unwrap();
    let history = ChatHistory::open_database(database).unwrap();
    assert!(history
        .threads("enwiki".into(), 1, 7001)
        .unwrap()
        .is_empty());
}

#[test]
fn page_bookmarks_reopen_the_newest_installed_revision_after_a_snapshot_update() {
    use wiki_ffi::reader_state::ReaderState;
    let dir = test_dir("bookmark-update");
    let library = library(&dir.0);
    let older = build_pack_at(&dir.0, "moon-older", 7000);
    let older = install(&library, &older).unwrap().digest;
    let state = ReaderState::new(dir.0.join("state").to_string_lossy().into_owned()).unwrap();
    assert!(state
        .toggle_bookmark("enwiki".into(), 1, 7001, None)
        .unwrap());

    // A newer snapshot of the same page arrives in another pack.
    let newer = build_pack_at(&dir.0, "moon-newer", 8000);
    install(&library, &newer).unwrap();
    library.remove_pack(older).unwrap();

    // The bookmark survived and is page-level: reopening it by page ID
    // (as both apps do) gives the newest installed revision.
    let saved = state.saved_content(Some(library.clone())).unwrap();
    assert_eq!(saved.bookmarks.len(), 1);
    assert_eq!(saved.bookmarks[0].page_id, 1);
    assert_eq!(
        saved.bookmarks[0].revision_id, 7001,
        "the saved revision is kept"
    );
    let page = library
        .open_page("enwiki".into(), saved.bookmarks[0].page_id)
        .unwrap()
        .unwrap();
    assert_eq!(page.revision_id, 8001);

    // And it survives a restart of both stores.
    drop(state);
    let reopened = ReaderState::new(dir.0.join("state").to_string_lossy().into_owned()).unwrap();
    assert!(reopened.is_bookmarked("enwiki".into(), 1).unwrap());
}

/// UX-004: the Offline action tells a pack article from one that needs a
/// connection; pack articles are managed with their pack.
#[test]
fn the_offline_status_names_pack_articles_and_online_only_ones() {
    use wiki_ffi::saved_offline::OfflineAvailability;
    let dir = test_dir("offline-status");
    let pack = build_pack(&dir.0, "moon-pack");
    let library = library(&dir.0);
    install(&library, &pack).unwrap();
    let in_pack = library
        .article_offline_status("enwiki".into(), 1, true)
        .unwrap();
    assert_eq!(in_pack.availability, OfflineAvailability::PackOwned);
    assert_eq!(in_pack.pack_revision, Some(7001));
    assert_eq!(in_pack.label, "In an installed pack");
    assert!(in_pack.description.contains("Wikipedia & Offline Data"));
    assert_eq!(in_pack.saved, None);
    let elsewhere = library
        .article_offline_status("enwiki".into(), 99, false)
        .unwrap();
    assert_eq!(elsewhere.availability, OfflineAvailability::OnlineOnly);
    assert_eq!(elsewhere.pack_revision, None);
    assert_eq!(
        library.article_offline_status("bad project".into(), 1, false),
        Err(LibraryError::InvalidInput)
    );
    // Nothing saved: removing is a no-op and the pack is untouched.
    assert!(!library.remove_saved_article("enwiki".into(), 1).unwrap());
    assert!(library
        .open_reader_page("enwiki".into(), 1, false)
        .unwrap()
        .is_some());
}
