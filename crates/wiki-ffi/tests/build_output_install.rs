//! REM-002.5: what a build finishes with — more than one article pack plus
//! an image volume — installs through the library both apps use
//! (`OfflineLibrary`; the desktop app wraps the same one), survives a
//! restart (a new `OfflineLibrary` on the same folder), and searches and
//! renders offline from every pack. A corrupt volume is refused without
//! touching the article packs, and a build that cannot finish offers
//! nothing.
//!
//! Single-pack parity of the CLI and the app's build jobs, interrupted jobs
//! and a missing volume are covered by `public_dump_pack` tests in
//! `wiki-pack-builder` and by `offline_matrix.rs`. A build job and the CLI
//! both finish through `build_output::complete`, so the multi-pack set is
//! made here with `complete_with` (the same code, a small pack size) and
//! checked to be reproducible.

mod support;

use std::path::{Path, PathBuf};

use support::{article, test_dir};
use wiki_ffi::android::{ArticlePage, LibraryError, OfflineLibrary, PackKind, PackTrust};
use wiki_pack_builder::build_output::{complete_with, BuildOutput};
use wiki_pack_builder::pack_build::{DumpSource, PackDefinition, DEFINITION_SCHEMA};
use wiki_pack_builder::public_dump_pack::{
    render_dump_article, write_dump_pack, DumpMediaStore, DumpPackIdentity, DumpSelection,
};
use wiki_source::media_download::MediaFileTransport;
use wiki_source::online_fetch::MediaWikiTransport;
use wiki_source::public_dump_page_meta::PublicDumpPage;

const HYPOTENUSE_PARSE: &str =
    include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.parse.json");
const HYPOTENUSE_IMAGES: &str =
    include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.images.json");
const SVGS: [(&str, &[u8]); 3] = [
    (
        "Hypotenuse.svg",
        include_bytes!("../../../fixtures/wikimedia/commonswiki/Hypotenuse.svg"),
    ),
    (
        "Pythagorean.svg",
        include_bytes!("../../../fixtures/wikimedia/commonswiki/Pythagorean.svg"),
    ),
    (
        "Trigono_sine_en2.svg",
        include_bytes!("../../../fixtures/wikimedia/commonswiki/Trigono_sine_en2.svg"),
    ),
];

/// Replays the recorded Hypotenuse replies (as `offline_matrix.rs` does).
struct Replay;

impl MediaWikiTransport for Replay {
    type Error = String;
    fn get(&mut self, url: &str, _max: usize) -> Result<Vec<u8>, String> {
        if url.contains("action=parse") {
            Ok(HYPOTENUSE_PARSE.as_bytes().to_vec())
        } else if url.contains("prop=imageinfo") {
            Ok(HYPOTENUSE_IMAGES.as_bytes().to_vec())
        } else {
            Err(format!("unexpected request {url}"))
        }
    }
}

impl MediaFileTransport for Replay {
    type Error = String;
    fn get_media(&mut self, url: &str, accept: &str, _max: usize) -> Result<Vec<u8>, String> {
        if accept == "image/svg+xml" {
            let name = url.rsplit('/').next().unwrap();
            return SVGS
                .iter()
                .find(|(file, _)| *file == name)
                .map(|(_, bytes)| bytes.to_vec())
                .ok_or_else(|| format!("no recorded original {url}"));
        }
        Ok(support::RED_PNG.to_vec())
    }
}

fn definition() -> PackDefinition {
    PackDefinition {
        schema: DEFINITION_SCHEMA,
        definition_id: "multi_output".into(),
        pack_id: "multi-output".into(),
        name: "multi-output".into(),
        project: "enwiki".into(),
        language: "en".into(),
        source: DumpSource {
            generation: "2026-11-01".into(),
            inventory_sha256: "ab".repeat(32),
            member: "enwiki-20261101-pages-articles.xml.bz2".into(),
            member_sha256: "ef".repeat(32),
        },
        include: Vec::new(),
        exclude: Vec::new(),
        categories: None,
        image_width: None,
    }
}

/// (page ID, title, a word only that article holds)
const TEXT_ARTICLES: [(u64, &str, &str); 7] = [
    (11, "Aardvark", "termites"),
    (12, "Bobbin", "spindle"),
    (13, "Cormorant", "fishing"),
    (14, "Dulcimer", "hammered"),
    (15, "Egret", "plumage"),
    (16, "Fjord", "glacial"),
    (17, "Gazebo", "pavilion"),
];

/// The builder's verified single pack: Hypotenuse with its three images and
/// seven text-only articles.
fn built_pack(dir: &Path) -> PathBuf {
    let mut media = DumpMediaStore::create(&dir.join("media")).unwrap();
    let hypotenuse = render_dump_article(
        &mut Replay,
        "enwiki",
        "en",
        &DumpSelection {
            page: PublicDumpPage {
                page_id: 251366,
                title: "Hypotenuse".into(),
                namespace: 0,
                revision_id: 1383416967,
                timestamp: "2026-11-02T15:48:37Z".into(),
                redirect_target: None,
            },
            aliases: Vec::new(),
            passed_over: Vec::new(),
        },
        &mut media,
        None,
    )
    .unwrap();
    let mut articles = vec![hypotenuse];
    for (page_id, title, word) in TEXT_ARTICLES {
        articles.push(article(
            page_id,
            title,
            &format!("{title} is described by the word {word}."),
        ));
    }
    articles.sort_by_key(|article| article.key.page_id);
    let path = dir.join("multi-output.wpack");
    let mut out = std::fs::File::create(&path).unwrap();
    write_dump_pack(
        &articles,
        &media,
        &DumpPackIdentity {
            pack_id: "multi-output",
            project: "enwiki",
            generation: "2026-11-01",
            inventory_sha256: &"ab".repeat(32),
            definition_sha256: &"cd".repeat(32),
            definition_id: "multi_output",
        },
        &dir.join("tree"),
        &mut out,
    )
    .unwrap();
    path
}

/// Finish `built` into `dir/name` with two articles to a pack.
fn finish(dir: &Path, built: &Path, name: &str) -> (PathBuf, Vec<BuildOutput>) {
    let folder = dir.join(name);
    let outputs = complete_with(&definition(), built, &folder, 2).unwrap();
    (folder, outputs)
}

fn article_files(outputs: &[BuildOutput]) -> Vec<&BuildOutput> {
    outputs
        .iter()
        .filter(|output| output.kind == "articles")
        .collect()
}

fn open_titled(library: &OfflineLibrary, title: &str) -> ArticlePage {
    let hit = library
        .search(title.to_owned(), 10)
        .unwrap()
        .into_iter()
        .find(|hit| hit.title == title)
        .unwrap_or_else(|| panic!("search did not list {title}"));
    library
        .open_page(hit.project, hit.page_id)
        .unwrap()
        .unwrap_or_else(|| panic!("{title} did not open"))
}

/// Every article of the build, found by title and by a word in its body,
/// and opened, from whichever pack holds it.
fn assert_every_article_reads(library: &OfflineLibrary) {
    for (_, title, word) in TEXT_ARTICLES {
        let page = open_titled(library, title);
        assert!(page.html.contains(word), "{title}: {}", page.html);
        let by_body = library.search(word.to_owned(), 5).unwrap();
        assert!(
            by_body.iter().any(|hit| hit.title == title),
            "searching {word:?} did not find {title}"
        );
    }
    open_titled(library, "Hypotenuse");
}

#[test]
fn a_multi_pack_build_installs_restarts_and_reads_offline() {
    let dir = test_dir("rem002-5-multi");
    let built = built_pack(&dir.0);
    let (folder, outputs) = finish(&dir.0, &built, "set-a");

    // More than one article pack, one image volume, volumes first, and no
    // file in the folder that is not listed.
    let articles = article_files(&outputs);
    assert!(articles.len() >= 2, "{outputs:?}");
    assert_eq!(outputs.iter().filter(|o| o.kind == "images").count(), 1);
    assert_eq!(outputs[0].kind, "images", "volumes install first");
    assert_eq!(
        articles.iter().map(|o| o.articles).sum::<u64>(),
        1 + TEXT_ARTICLES.len() as u64,
        "every article is in exactly one pack"
    );
    let mut listed: Vec<_> = outputs.iter().map(|o| o.file.clone()).collect();
    let mut on_disk: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    listed.sort();
    on_disk.sort();
    assert_eq!(listed, on_disk);

    // Install every output through the public library API.
    let library = support::library(&dir.0);
    for output in &outputs {
        let pack = support::install(&library, &folder.join(&output.file)).unwrap();
        assert_eq!(pack.digest, output.digest, "{}", output.file);
    }
    let installed = library.list_packs().unwrap();
    assert_eq!(installed.len(), outputs.len());
    assert_eq!(
        installed
            .iter()
            .filter(|p| p.kind == PackKind::Articles)
            .count(),
        articles.len()
    );
    assert_every_article_reads(&library);
    let figures = open_titled(&library, "Hypotenuse");
    assert!(figures.unavailable_images.is_empty());
    assert_eq!(figures.images.len(), 3);

    // Restart: a new library on the same folder sees the same packs and
    // reads the same pages, offline.
    let before: Vec<_> = installed.iter().map(|p| p.digest.clone()).collect();
    let page_before = open_titled(&library, "Hypotenuse").html;
    drop(library);
    let library = support::library(&dir.0);
    let after: Vec<_> = library
        .list_packs()
        .unwrap()
        .iter()
        .map(|p| p.digest.clone())
        .collect();
    assert_eq!(after.len(), before.len());
    for digest in &before {
        assert!(after.contains(digest), "{digest} lost over a restart");
    }
    assert_every_article_reads(&library);
    assert_eq!(open_titled(&library, "Hypotenuse").html, page_before);

    // Equivalent builds are the same set: finishing the same built pack
    // again (as the CLI and an app job both do) gives the same names,
    // digests and bytes.
    let (again, repeated) = finish(&dir.0, &built, "set-b");
    assert_eq!(outputs, repeated);
    for output in &outputs {
        assert_eq!(
            std::fs::read(folder.join(&output.file)).unwrap(),
            std::fs::read(again.join(&output.file)).unwrap(),
            "{}",
            output.file
        );
    }
}

#[test]
fn a_corrupt_volume_is_refused_and_the_article_packs_stay_readable() {
    let dir = test_dir("rem002-5-corrupt");
    let built = built_pack(&dir.0);
    let (folder, outputs) = finish(&dir.0, &built, "set");
    let volume = outputs.iter().find(|o| o.kind == "images").unwrap();
    let volume_path = folder.join(&volume.file);

    // Flip one byte in the middle of the volume.
    let mut bytes = std::fs::read(&volume_path).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x01;
    std::fs::write(&volume_path, bytes).unwrap();

    let library = support::library(&dir.0);
    let mut refused = 0;
    for output in &outputs {
        let result = support::install(&library, &folder.join(&output.file));
        if output.kind == "images" {
            assert!(result.is_err(), "the corrupt volume installed");
            refused += 1;
        } else {
            result.unwrap();
        }
    }
    assert_eq!(refused, 1);
    let articles = article_files(&outputs).len();
    let check = |library: &OfflineLibrary| {
        let packs = library.list_packs().unwrap();
        assert_eq!(packs.len(), articles, "only the article packs: {packs:?}");
        assert!(packs.iter().all(|p| p.kind == PackKind::Articles));
        assert_every_article_reads(library);
        // The text and notes are there; the figures wait for their volume.
        let page = open_titled(library, "Hypotenuse");
        assert!(!page.unavailable_images.is_empty());
        assert!(page.html.contains("foundation-image-unavailable"));
        assert!(page
            .html
            .contains("It is always the longest side of the triangle."));
    };
    check(&library);

    // Nothing half-installed after a restart, and the intact volume then
    // installs and draws the figures.
    drop(library);
    let library = support::library(&dir.0);
    check(&library);
    let (_, good) = finish(&dir.0, &built, "set-good");
    assert_eq!(good, outputs, "the rebuilt volume is the one that was cut");
    support::install(&library, &dir.0.join("set-good").join(&volume.file)).unwrap();
    let page = open_titled(&library, "Hypotenuse");
    assert!(page.unavailable_images.is_empty());
    assert_eq!(page.images.len(), 3);
}

#[test]
fn a_build_that_cannot_finish_offers_nothing_to_install() {
    let dir = test_dir("rem002-5-incomplete");
    let built = built_pack(&dir.0);

    // A built pack that is missing, and one cut short: no folder, and no
    // partial folder left beside it.
    let cut = dir.0.join("cut.wpack");
    let bytes = std::fs::read(&built).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    for (name, source) in [("missing", dir.0.join("absent.wpack")), ("cut", cut)] {
        let folder = dir.0.join(name);
        assert!(
            complete_with(&definition(), &source, &folder, 2).is_err(),
            "{name}"
        );
        assert!(!folder.exists(), "{name}: a folder was offered");
        assert!(!dir.0.join(format!(".{name}.part")).exists(), "{name}");
    }

    // A destination that exists is never written into.
    let taken = dir.0.join("taken");
    std::fs::create_dir(&taken).unwrap();
    assert!(complete_with(&definition(), &built, &taken, 2).is_err());
    assert_eq!(std::fs::read_dir(&taken).unwrap().count(), 0);
}

// ---------------------------------------------------------------------
// The build job and the CLI build the same multi-article set.
// ---------------------------------------------------------------------

/// The dump member's name (the definition pins it).
const MEMBER: &str = "enwiki-2026-11-01-p1p2.xml.bz2";
const HYPOTENUSE_REVISION: u64 = 1383416967;

/// A dump holding Hypotenuse (three images), the seven text articles, and a
/// redirect and a talk page that no definition selects.
fn parity_dump() -> Vec<u8> {
    use std::io::Write;
    let mut xml = String::from("<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>");
    xml.push_str(&format!(
        "<page><title>Hypotenuse</title><ns>0</ns><id>251366</id><revision><id>{HYPOTENUSE_REVISION}</id>\
         <timestamp>2026-11-02T15:48:37Z</timestamp><text>x</text></revision></page>"
    ));
    for (page_id, title, _) in TEXT_ARTICLES {
        xml.push_str(&format!(
            "<page><title>{title}</title><ns>0</ns><id>{page_id}</id><revision><id>{}</id>\
             <timestamp>2026-10-30T00:00:00Z</timestamp><text>x</text></revision></page>",
            parity_revision(page_id)
        ));
    }
    xml.push_str(
        "<page><title>Hypotenuses</title><ns>0</ns><id>99</id><redirect title=\"Hypotenuse\" />\
         <revision><id>5</id><timestamp>2020-01-01T00:00:00Z</timestamp><text>#REDIRECT</text></revision></page>\
         <page><title>Talk:Hypotenuse</title><ns>1</ns><id>7</id><revision><id>6</id>\
         <timestamp>2020-01-01T00:00:00Z</timestamp><text>t</text></revision></page></mediawiki>",
    );
    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
    encoder.write_all(xml.as_bytes()).unwrap();
    encoder.finish().unwrap()
}

fn parity_revision(page_id: u64) -> u64 {
    9_000 + page_id
}

fn parity_definition(member_sha256: &str) -> PackDefinition {
    let mut definition = definition();
    definition.definition_id = "parity_set".into();
    definition.pack_id = "parity-set".into();
    definition.name = "parity-set".into();
    definition.source.member = MEMBER.into();
    definition.source.member_sha256 = member_sha256.into();
    definition.include = std::iter::once("Hypotenuse")
        .chain(TEXT_ARTICLES.iter().map(|(_, title, _)| *title))
        .map(str::to_owned)
        .collect();
    definition
}

/// Replays the recorded Hypotenuse reply for its revision and a short
/// text-only reply for each text article's, so one build holds eight
/// articles and three images. No network.
struct ParityReplay;

impl MediaWikiTransport for ParityReplay {
    type Error = String;
    fn get(&mut self, url: &str, max: usize) -> Result<Vec<u8>, String> {
        if url.contains("action=parse") {
            let revision: u64 = url
                .split("oldid=")
                .nth(1)
                .map(|rest| {
                    rest.chars()
                        .take_while(char::is_ascii_digit)
                        .collect::<String>()
                })
                .and_then(|digits| digits.parse().ok())
                .ok_or_else(|| format!("no revision in {url}"))?;
            if revision == HYPOTENUSE_REVISION {
                return Replay.get(url, max);
            }
            let (page_id, title, word) = TEXT_ARTICLES
                .iter()
                .find(|(page_id, ..)| parity_revision(*page_id) == revision)
                .ok_or_else(|| format!("no recorded article for revision {revision}"))?;
            return Ok(format!(
                "{{\"parse\":{{\"title\":\"{title}\",\"pageid\":{page_id},\"revid\":{revision},\
                 \"text\":\"<p>{title} is described by the word {word}.</p>\"}}}}"
            )
            .into_bytes());
        }
        Replay.get(url, max)
    }
}

impl MediaFileTransport for ParityReplay {
    type Error = String;
    fn get_media(&mut self, url: &str, accept: &str, max: usize) -> Result<Vec<u8>, String> {
        Replay.get_media(url, accept, max)
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

/// REM-002.5: the same multi-article source, built as a workspace build job
/// (the desktop app's builder: `Workspace::create_job` and `BuildJob::run`)
/// and as the CLI builds it (`wiki-pack build`: `build_pack`, then
/// `build_output::complete`, as `tools/wiki-pack`'s `run_build` does), gives
/// byte-identical files that install into the same library.
///
/// Both paths call `complete`, whose pack size is fixed at
/// `DEFAULT_ARTICLES_PER_PACK`, and one build selects at most
/// `MAX_DUMP_PACK_ARTICLES` articles: a build can therefore never yield more
/// than one article pack (asserted below, so a change to either limit shows
/// up here). The several-article-pack split is the same `convert` code with
/// a smaller pack size, covered by the tests above.
#[test]
fn the_build_job_and_the_cli_build_byte_identical_sets_that_install_the_same() {
    use wiki_pack_builder::build_job::Takeover;
    use wiki_pack_builder::pack_build::{build_pack, MapSources};
    use wiki_pack_builder::workspace::Workspace;

    const {
        assert!(
            wiki_pack_builder::public_dump_pack::MAX_DUMP_PACK_ARTICLES
                <= wiki_pack_builder::convert_v2::DEFAULT_ARTICLES_PER_PACK,
            "a build can only make one article pack"
        );
    }

    let dir = test_dir("rem002-5-parity");
    let dump = parity_dump();
    let definition = parity_definition(&sha256_hex(&dump));
    let source_dir = dir.0.join("source");
    std::fs::create_dir(&source_dir).unwrap();
    let member = source_dir.join(MEMBER);
    std::fs::write(&member, &dump).unwrap();

    // The CLI: build the verified pack, then finish it.
    let built = dir.0.join(".cli.built.wpack");
    let cli_report = build_pack(
        &definition,
        &member,
        &dir.0.join("cli-tree"),
        &built,
        &mut ParityReplay,
        &MapSources::default(),
        &mut |_| {},
    )
    .unwrap();
    let cli_folder = dir.0.join("cli");
    let cli_files =
        wiki_pack_builder::build_output::complete(&definition, &built, &cli_folder).unwrap();

    // The app: import the source into a workspace and run a job.
    let workspace = Workspace::open(&dir.0.join("ws")).unwrap();
    workspace.save_definition(&definition).unwrap();
    workspace
        .import_source(&definition, &member, &mut |_| {})
        .unwrap();
    let job_id = workspace.create_job(&definition.definition_id).unwrap();
    let job = workspace.job(&job_id).unwrap();
    let job_report = job
        .run(
            &mut ParityReplay,
            &MapSources::default(),
            Takeover::IfStale,
            &mut |_| {},
        )
        .unwrap();
    let set = job.artifacts().unwrap().unwrap();
    let job_files: Vec<BuildOutput> = set.files.iter().map(|f| f.output.clone()).collect();

    // The same reports and the same file list (names, sizes, digests).
    assert_eq!(cli_report.articles, 1 + TEXT_ARTICLES.len());
    assert_eq!(cli_report.articles, job_report.articles);
    assert_eq!(cli_report.images, job_report.images);
    assert_eq!(cli_files, job_files);
    assert_eq!(
        article_files(&cli_files)
            .iter()
            .map(|o| o.articles)
            .sum::<u64>(),
        1 + TEXT_ARTICLES.len() as u64
    );
    assert!(!article_files(&cli_files).is_empty());
    assert!(cli_files.iter().any(|o| o.kind == "images"));
    assert_eq!(cli_files[0].kind, "images", "volumes install first");

    // Byte for byte, and nothing else in either folder.
    let mut cli_names: Vec<_> = std::fs::read_dir(&cli_folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    cli_names.sort();
    let mut job_names: Vec<_> = std::fs::read_dir(set.files[0].path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    job_names.sort();
    assert_eq!(cli_names, job_names);
    for file in &set.files {
        let from_cli = std::fs::read(cli_folder.join(&file.output.file)).unwrap();
        let from_job = std::fs::read(&file.path).unwrap();
        assert_eq!(from_cli.len() as u64, file.output.bytes);
        assert_eq!(
            sha256_hex(&from_cli),
            sha256_hex(&from_job),
            "{}",
            file.output.file
        );
        assert_eq!(from_cli, from_job, "{}", file.output.file);
    }

    // Both install, in order, into fresh libraries and read the same.
    let mut seen = Vec::new();
    for (label, paths) in [
        (
            "cli",
            wiki_pack_builder::build_output::paths(&cli_folder, &cli_files),
        ),
        ("job", set.files.iter().map(|f| f.path.clone()).collect()),
    ] {
        let root = dir.0.join(format!("library-{label}"));
        std::fs::create_dir(&root).unwrap();
        let library = support::library(&root);
        for path in &paths {
            support::install(&library, path).unwrap();
        }
        let mut packs: Vec<_> = library
            .list_packs()
            .unwrap()
            .into_iter()
            .map(|p| (p.pack_id, p.digest))
            .collect();
        packs.sort();
        assert_eq!(packs.len(), cli_files.len());
        assert_every_article_reads(&library);
        let mut titles: Vec<_> = TEXT_ARTICLES
            .iter()
            .map(|(_, title, _)| (*title).to_owned())
            .chain(["Hypotenuse".to_owned()])
            .collect();
        titles.sort();
        let page = open_titled(&library, "Hypotenuse");
        assert_eq!(page.images.len(), 3, "{label}");
        assert!(page.unavailable_images.is_empty(), "{label}");
        seen.push((packs, titles, page.html));
    }
    assert_eq!(seen[0], seen[1], "the same packs, titles and page");
}

/// REM-002.5: a real build job's pack becomes a set with several article
/// packs, which installs, restarts and reads offline from every pack.
///
/// A build job and `wiki-pack build` finish a build at the converter's
/// default of 5,000 articles to a pack, and one build holds at most 500
/// articles, so their own sets have exactly one article pack (asserted in
/// the test above). The converter's pack size is a public knob, though
/// (`wiki-pack convert-v2 --per-pack`, `ConvertOptions::articles_per_pack`),
/// and a series-input job exists to hand its verified built pack to that
/// conversion. This test runs the job for real (`BuildJob::run` over the
/// parity dump), converts the pack it keeps with two articles to a pack and
/// the build's own names, and installs the whole set through
/// `OfflineLibrary`.
#[test]
fn a_build_jobs_pack_converted_into_several_article_packs_installs_and_reads_offline() {
    use wiki_pack_builder::build_job::{BuildJob, Takeover};
    use wiki_pack_builder::build_output::output_names;
    use wiki_pack_builder::convert_v2::{convert, ConvertOptions, SubjectInput};
    use wiki_pack_builder::pack_build::MapSources;

    let dir = test_dir("rem002-5-job-multi");
    let dump = parity_dump();
    let definition = parity_definition(&sha256_hex(&dump));
    let member = dir.0.join(MEMBER);
    std::fs::write(&member, &dump).unwrap();

    let job =
        BuildJob::create_series_input(&dir.0.join("jobs"), "multi", &definition, &member).unwrap();
    let report = job
        .run(
            &mut ParityReplay,
            &MapSources::default(),
            Takeover::IfStale,
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(report.articles, 1 + TEXT_ARTICLES.len());
    let built = job.series_input_pack().unwrap().expect("the job's pack");

    let folder = dir.0.join("set");
    let converted = convert(
        &[SubjectInput {
            subject: definition.definition_id.replace('_', "-"),
            packs: vec![built],
        }],
        &folder,
        &ConvertOptions {
            names: Some(output_names(&definition)),
            articles_per_pack: 2,
            ..ConvertOptions::default()
        },
    )
    .unwrap();
    let mut packs: Vec<_> = converted.packs.iter().collect();
    packs.sort_by_key(|pack| {
        (
            pack.kind != wiki_pack_format::v2::manifest::PackKind::Images,
            pack.path.clone(),
        )
    });
    let article_packs = packs
        .iter()
        .filter(|pack| pack.kind == wiki_pack_format::v2::manifest::PackKind::Articles)
        .count();
    assert!(article_packs >= 2, "{packs:?}");
    assert_eq!(
        packs.iter().map(|pack| pack.articles).sum::<u64>(),
        1 + TEXT_ARTICLES.len() as u64
    );

    let library = support::library(&dir.0);
    for pack in &packs {
        let installed = support::install(&library, &pack.path).unwrap();
        assert_eq!(installed.digest, pack.digest);
    }
    assert_every_article_reads(&library);
    assert_eq!(open_titled(&library, "Hypotenuse").images.len(), 3);

    // Restart, then read every article again, offline.
    drop(library);
    let library = support::library(&dir.0);
    assert_eq!(library.list_packs().unwrap().len(), packs.len());
    assert_every_article_reads(&library);
    let page = open_titled(&library, "Hypotenuse");
    assert_eq!(page.images.len(), 3);
    assert!(page.unavailable_images.is_empty());
}

// ---------------------------------------------------------------------
// Several article packs: the job and CLI paths, and Android's calls.
// ---------------------------------------------------------------------

/// The parity dump's pack as a build job makes it (a series-input job keeps
/// it) and as `wiki-pack build` makes it, each with its build report.
fn job_and_cli_built(
    dir: &Path,
) -> (
    PackDefinition,
    (PathBuf, wiki_pack_builder::pack_build::BuildReport),
    (PathBuf, wiki_pack_builder::pack_build::BuildReport),
) {
    use wiki_pack_builder::build_job::{BuildJob, Takeover};
    use wiki_pack_builder::pack_build::{build_pack, MapSources};

    let dump = parity_dump();
    let definition = parity_definition(&sha256_hex(&dump));
    let member = dir.join(MEMBER);
    std::fs::write(&member, &dump).unwrap();

    let job =
        BuildJob::create_series_input(&dir.join("jobs"), "multi", &definition, &member).unwrap();
    let job_report = job
        .run(
            &mut ParityReplay,
            &MapSources::default(),
            Takeover::IfStale,
            &mut |_| {},
        )
        .unwrap();
    let job_built = job.series_input_pack().unwrap().expect("the job's pack");

    let cli_built = dir.join(".cli.built.wpack");
    let cli_report = build_pack(
        &definition,
        &member,
        &dir.join("cli-tree"),
        &cli_built,
        &mut ParityReplay,
        &MapSources::default(),
        &mut |_| {},
    )
    .unwrap();
    (definition, (job_built, job_report), (cli_built, cli_report))
}

/// REM-002.5: with a small pack size the job's pack and the CLI's finish as
/// the same several article packs and image volume, byte for byte, with the
/// same report, including the installed size measured by a scratch install.
#[test]
fn several_article_packs_are_byte_identical_from_the_job_and_cli_paths() {
    use wiki_pack_builder::build_output::installed_bytes;

    let dir = test_dir("rem002-5-multi-parity");
    let (definition, (job_built, job_report), (cli_built, cli_report)) = job_and_cli_built(&dir.0);
    assert_eq!(job_report, cli_report, "the same build report");

    let job_folder = dir.0.join("job-set");
    let cli_folder = dir.0.join("cli-set");
    let job_files = complete_with(&definition, &job_built, &job_folder, 2).unwrap();
    let cli_files = complete_with(&definition, &cli_built, &cli_folder, 2).unwrap();
    assert_eq!(job_files, cli_files);
    assert!(article_files(&job_files).len() >= 2, "{job_files:?}");
    assert!(job_files.iter().any(|output| output.kind == "images"));
    for output in &job_files {
        assert_eq!(
            std::fs::read(job_folder.join(&output.file)).unwrap(),
            std::fs::read(cli_folder.join(&output.file)).unwrap(),
            "{}",
            output.file
        );
    }
    let installed = installed_bytes(&job_folder, &job_files).unwrap();
    assert!(installed > 0);
    assert_eq!(installed, installed_bytes(&cli_folder, &cli_files).unwrap());
}

/// Import `files` with the exported calls Android's folder import makes
/// (`PackFolderImport.kt`): skip a pack `pack_is_installed` reports,
/// otherwise copy it into a holding folder and `install_pack_file` it, one
/// file's failure not stopping the rest. Returns each file's outcome.
fn import_folder_as_android(
    library: &OfflineLibrary,
    files: &[PathBuf],
    holding: &Path,
) -> Vec<(String, Result<bool, LibraryError>)> {
    std::fs::create_dir_all(holding).unwrap();
    files
        .iter()
        .map(|file| {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let max = std::fs::metadata(file).unwrap().len();
            let outcome = match library.pack_is_installed(support::source(file), max) {
                Ok(true) => Ok(false),
                Ok(false) => {
                    let copy = holding.join(&name);
                    std::fs::copy(file, &copy).unwrap();
                    let installed = library.install_pack_file(
                        copy.to_string_lossy().into_owned(),
                        std::sync::Arc::new(support::Reviewer::default()),
                        max,
                    );
                    let _ = std::fs::remove_file(&copy);
                    installed.map(|_| true)
                }
                Err(error) => Err(error),
            };
            (name, outcome)
        })
        .collect()
}

/// REM-002.5: a set of several article packs and an image volume installs
/// through Android's exported folder-import calls, in the folder's name
/// order (article packs before their volume), restarts and reads offline.
/// With the volume damaged, the article packs install, the volume is
/// refused and its images are reported unavailable; the good volume then
/// completes the set without reinstalling the rest.
#[test]
fn androids_folder_import_calls_install_a_multi_pack_set_and_refuse_a_damaged_volume() {
    let dir = test_dir("rem002-5-android");
    let (definition, (built, _), _) = job_and_cli_built(&dir.0);
    let folder = dir.0.join("set");
    let outputs = complete_with(&definition, &built, &folder, 2).unwrap();
    let articles = article_files(&outputs).len();
    assert!(articles >= 2, "{outputs:?}");
    let volume = outputs.iter().find(|o| o.kind == "images").unwrap();
    let mut files: Vec<_> = outputs.iter().map(|o| folder.join(&o.file)).collect();
    files.sort();

    // The whole set.
    let root = dir.0.join("whole");
    let library = support::library(&root);
    for (name, outcome) in import_folder_as_android(&library, &files, &root.join("holding")) {
        assert!(matches!(outcome, Ok(true)), "{name}: {outcome:?}");
    }
    drop(library);
    let library = support::library(&root);
    let packs = library.list_packs().unwrap();
    assert_eq!(packs.len(), outputs.len());
    assert!(packs.iter().all(|pack| pack.images_complete), "{packs:?}");
    assert!(packs
        .iter()
        .all(|pack| pack.trust == PackTrust::CustomIntegrityVerified));
    assert_every_article_reads(&library);
    assert_eq!(open_titled(&library, "Hypotenuse").images.len(), 3);
    // Importing the folder again changes nothing.
    for (name, outcome) in import_folder_as_android(&library, &files, &root.join("holding")) {
        assert!(matches!(outcome, Ok(false)), "{name}: {outcome:?}");
    }

    // A damaged volume.
    let damaged = dir.0.join("damaged");
    std::fs::create_dir(&damaged).unwrap();
    for file in &files {
        std::fs::copy(file, damaged.join(file.file_name().unwrap())).unwrap();
    }
    let volume_copy = damaged.join(&volume.file);
    let mut bytes = std::fs::read(&volume_copy).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x01;
    std::fs::write(&volume_copy, bytes).unwrap();
    let damaged_files: Vec<_> = files
        .iter()
        .map(|file| damaged.join(file.file_name().unwrap()))
        .collect();

    let root = dir.0.join("partial");
    let library = support::library(&root);
    for (name, outcome) in import_folder_as_android(&library, &damaged_files, &root.join("holding"))
    {
        if name == volume.file {
            assert!(outcome.is_err(), "the damaged volume installed");
        } else {
            assert!(matches!(outcome, Ok(true)), "{name}: {outcome:?}");
        }
    }
    drop(library);
    let library = support::library(&root);
    assert_eq!(library.list_packs().unwrap().len(), articles);
    assert_every_article_reads(&library);
    assert!(!open_titled(&library, "Hypotenuse")
        .unavailable_images
        .is_empty());

    // The good set over it: only the volume is new.
    for (name, outcome) in import_folder_as_android(&library, &files, &root.join("holding")) {
        assert!(
            matches!(outcome, Ok(new) if new == (name == volume.file)),
            "{name}: {outcome:?}"
        );
    }
    let page = open_titled(&library, "Hypotenuse");
    assert!(page.unavailable_images.is_empty());
    assert_eq!(page.images.len(), 3);
}
