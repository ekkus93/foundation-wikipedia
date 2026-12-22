//! REM-002.5: a Pack Builder job's set installed through the desktop's own
//! Tauri commands, invoked over IPC by name with the UI's arguments, on a
//! mock runtime whose app data directory is a temporary folder. Only the two
//! commands that open a native dialog are replaced: the folder picker by the
//! listing it returns (`folder_packs`), export by the workspace call it makes.
//! No network: the job replays recorded Wikimedia replies.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY};
use wiki_ffi::android::{pack_trust_label, PackTrust};
use wiki_pack_builder::build_job::{BuildJob, Takeover};
use wiki_pack_builder::build_output::{complete_with, BuildOutput};
use wiki_pack_builder::pack_build::{DumpSource, MapSources, PackDefinition, DEFINITION_SCHEMA};
use wiki_pack_builder::workspace::Workspace;
use wiki_source::media_download::MediaFileTransport;
use wiki_source::online_fetch::MediaWikiTransport;

use crate::{offline_packs, pack_builder};

const PARSE: &str =
    include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.parse.json");
const IMAGES: &str =
    include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.images.json");
const SVGS: [(&str, &[u8]); 3] = [
    ("Hypotenuse.svg", include_bytes!("../../../fixtures/wikimedia/commonswiki/Hypotenuse.svg")),
    ("Pythagorean.svg", include_bytes!("../../../fixtures/wikimedia/commonswiki/Pythagorean.svg")),
    (
        "Trigono_sine_en2.svg",
        include_bytes!("../../../fixtures/wikimedia/commonswiki/Trigono_sine_en2.svg"),
    ),
];
/// A valid 32×32 PNG, served for every thumbnail.
const PNG: [u8; 97] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x20, 0x08, 0x02, 0x00, 0x00, 0x00, 0xfc, 0x18, 0xed,
    0xa3, 0x00, 0x00, 0x00, 0x28, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0xed, 0xcd, 0x41, 0x09, 0x00,
    0x00, 0x08, 0x00, 0xb1, 0xeb, 0x9f, 0xcf, 0x40, 0xa6, 0xf0, 0x21, 0x0c, 0xf6, 0x5f, 0x53, 0xa7,
    0x12, 0x08, 0x04, 0x02, 0x81, 0x40, 0x20, 0x10, 0x08, 0x04, 0x5f, 0x82, 0x05, 0x89, 0x97, 0x50,
    0x2e, 0xe5, 0xe7, 0xaa, 0xd0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60,
    0x82,
];

const HYPOTENUSE: (u64, u64) = (251366, 1383416967);
/// (page ID, title, a word only that article holds)
const TEXT: [(u64, &str, &str); 4] = [
    (11, "Aardvark", "termites"),
    (12, "Bobbin", "spindle"),
    (13, "Cormorant", "fishing"),
    (14, "Dulcimer", "hammered"),
];
const MEMBER: &str = "enwiki-2026-11-01-p1p2.xml.bz2";

/// Replays the recorded replies; `images: false` fails every image download.
struct Replay {
    images: bool,
}

impl MediaWikiTransport for Replay {
    type Error = String;
    fn get(&mut self, url: &str, _max: usize) -> Result<Vec<u8>, String> {
        if url.contains("prop=imageinfo") {
            return Ok(IMAGES.as_bytes().to_vec());
        }
        if url.contains(&format!("oldid={}", HYPOTENUSE.1)) {
            return Ok(PARSE.as_bytes().to_vec());
        }
        for (page_id, title, word) in TEXT {
            let revision = 9000 + page_id;
            if url.contains(&format!("oldid={revision}")) {
                return Ok(json!({"parse": {"title": title, "pageid": page_id, "revid": revision,
                    "text": format!("<p>{title} is described by the word {word}.</p>")}})
                .to_string()
                .into_bytes());
            }
        }
        Err(format!("unexpected request {url}"))
    }
}

impl MediaFileTransport for Replay {
    type Error = String;
    fn get_media(&mut self, url: &str, accept: &str, _max: usize) -> Result<Vec<u8>, String> {
        if !self.images {
            return Err("offline".into());
        }
        if accept == "image/svg+xml" {
            let name = url.rsplit('/').next().unwrap_or_default();
            return SVGS
                .iter()
                .find(|(file, _)| *file == name)
                .map(|(_, bytes)| bytes.to_vec())
                .ok_or_else(|| format!("no recorded original {url}"));
        }
        Ok(PNG.to_vec())
    }
}

/// A temporary folder under `TMPDIR`, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("desktop-journey-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Best effort: a background search merge may still hold a file.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The dump member holding all five articles, and the definition selecting them.
fn source(dir: &Path) -> (PackDefinition, PathBuf) {
    use std::io::Write;
    let mut xml = String::from("<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>");
    let pages = TEXT
        .iter()
        .map(|(page_id, title, _)| (*page_id, *title, 9000 + page_id))
        .chain([(HYPOTENUSE.0, "Hypotenuse", HYPOTENUSE.1)]);
    for (page_id, title, revision) in pages {
        xml.push_str(&format!(
            "<page><title>{title}</title><ns>0</ns><id>{page_id}</id><revision><id>{revision}</id>\
             <timestamp>2026-10-30T00:00:00Z</timestamp><text>x</text></revision></page>"
        ));
    }
    xml.push_str("</mediawiki>");
    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
    encoder.write_all(xml.as_bytes()).unwrap();
    let dump = encoder.finish().unwrap();
    let member = dir.join(MEMBER);
    std::fs::write(&member, &dump).unwrap();
    let definition = PackDefinition {
        schema: DEFINITION_SCHEMA,
        definition_id: "desktop_journey".into(),
        pack_id: "desktop-journey".into(),
        name: "desktop-journey".into(),
        project: "enwiki".into(),
        language: "en".into(),
        source: DumpSource {
            generation: "2026-11-01".into(),
            inventory_sha256: "ab".repeat(32),
            member: MEMBER.into(),
            member_sha256: format!("{:x}", Sha256::digest(&dump)),
        },
        include: TEXT
            .iter()
            .map(|(_, title, _)| (*title).to_owned())
            .chain(["Hypotenuse".to_owned()])
            .collect(),
        exclude: Vec::new(),
        categories: None,
        image_width: None,
    };
    (definition, member)
}

/// A job in the app's own Pack Builder workspace under `data`.
fn workspace_job(data: &Path, dir: &Path) -> (Workspace, String) {
    let (definition, member) = source(dir);
    let workspace = Workspace::open(&data.join("pack-builder")).unwrap();
    workspace.save_definition(&definition).unwrap();
    workspace
        .import_source(&definition, &member, &mut |_| {})
        .unwrap();
    let id = workspace.create_job(&definition.definition_id).unwrap();
    (workspace, id)
}

fn run(job: &BuildJob, images: bool) -> bool {
    job.run(
        &mut Replay { images },
        &MapSources::default(),
        Takeover::IfStale,
        &mut |_| {},
    )
    .is_ok()
}

/// A finished job's built pack as several article packs (two articles to a
/// pack) and their image volume, in `dir/set`.
fn multi_pack_set(dir: &Path) -> (PathBuf, Vec<BuildOutput>) {
    let (definition, member) = source(dir);
    let job = BuildJob::create_series_input(&dir.join("jobs"), "multi", &definition, &member)
        .unwrap();
    assert!(run(&job, true));
    let built = job.series_input_pack().unwrap().expect("the job's pack");
    let folder = dir.join("set");
    let outputs = complete_with(&definition, &built, &folder, 2).unwrap();
    assert!(
        outputs.iter().filter(|o| o.kind == "articles").count() >= 2,
        "{outputs:?}"
    );
    assert_eq!(outputs.iter().filter(|o| o.kind == "images").count(), 1);
    (folder, outputs)
}

/// The app with its data in `data`: the commands the UI invokes.
struct Desktop(tauri::WebviewWindow<MockRuntime>);

impl Desktop {
    fn open(data: &Path) -> Self {
        let mut context = mock_context(noop_assets());
        // An absolute identifier replaces the user's data directory in
        // `app_data_dir`, so nothing outside `data` is touched.
        context.config_mut().identifier = data.to_string_lossy().into_owned();
        let app = mock_builder()
            .manage(offline_packs::OfflineLibraryState::default())
            .manage(offline_packs::ReviewedPacks::default())
            .invoke_handler(tauri::generate_handler![
                offline_packs::review_offline_packs,
                offline_packs::install_offline_packs,
                offline_packs::list_offline_packs,
                offline_packs::search_offline_packs,
                offline_packs::open_offline_page,
                pack_builder::builder_job_packs,
            ])
            .build(context)
            .unwrap();
        use tauri::Manager;
        assert_eq!(app.path().app_data_dir().unwrap(), data);
        Desktop(
            tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
                .build()
                .unwrap(),
        )
    }

    /// Quit: close the library so the next app can open the same data.
    fn quit(self) {
        use tauri::Manager;
        self.0.state::<offline_packs::OfflineLibraryState>().close();
    }

    fn invoke(&self, command: &str, args: Value) -> Result<Value, String> {
        tauri::test::get_ipc_response(
            &self.0,
            tauri::webview::InvokeRequest {
                cmd: command.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: if cfg!(windows) { "http://tauri.localhost" } else { "tauri://localhost" }
                    .parse()
                    .unwrap(),
                body: tauri::ipc::InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
        .map_err(|error| error.as_str().map_or_else(|| error.to_string(), str::to_owned))
    }

    /// Review `paths` and install what was shown.
    fn install(&self, paths: &[String]) -> (Value, Result<Value, String>) {
        let review = self
            .invoke("review_offline_packs", json!({ "paths": paths }))
            .unwrap();
        let installed = self.invoke("install_offline_packs", json!({}));
        (review, installed)
    }

    fn packs(&self) -> Vec<Value> {
        self.invoke("list_offline_packs", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .clone()
    }

    /// The article's page as `open_offline_page` returns it:
    /// `[page, revision, title, html, unavailable images, omitted images]`.
    fn open_page(&self, page_id: u64) -> Value {
        self.invoke(
            "open_offline_page",
            json!({ "project": "enwiki", "pageId": page_id }),
        )
        .unwrap()
    }

    /// Every article is found by title and body word and opens.
    fn every_article_reads(&self) {
        let found = |query: &str, page_id: u64| {
            let hits = self
                .invoke("search_offline_packs", json!({ "query": query }))
                .unwrap();
            assert!(
                hits.as_array().unwrap().iter().any(|hit| hit[1] == page_id),
                "{query}: {hits}"
            );
        };
        for (page_id, title, word) in TEXT {
            found(title, page_id);
            found(word, page_id);
            let page = self.open_page(page_id);
            assert_eq!(page[2], title);
            assert!(page[3].as_str().unwrap().contains(word), "{page}");
        }
        found("Hypotenuse", HYPOTENUSE.0);
        assert_eq!(self.open_page(HYPOTENUSE.0)[2], "Hypotenuse");
    }

    /// Every installed pack is custom, and every image volume an article
    /// pack names is present.
    fn assert_complete(&self, packs: usize) {
        let listed = self.packs();
        assert_eq!(listed.len(), packs, "{listed:?}");
        let custom = pack_trust_label(PackTrust::CustomIntegrityVerified);
        for pack in &listed {
            assert_eq!(pack["trust_label"], custom.as_str(), "{pack}");
            assert_eq!(pack["available"], true, "{pack}");
            assert_eq!(pack["images_complete"], true, "{pack}");
            assert_eq!(pack["missing_volumes"], json!([]), "{pack}");
        }
        let volumes: Vec<&Value> = listed
            .iter()
            .flat_map(|pack| pack["volumes"].as_array().unwrap())
            .collect();
        assert!(!volumes.is_empty());
        assert!(volumes.iter().all(|volume| volume["status"] == "present"));
        let page = self.open_page(HYPOTENUSE.0);
        assert_eq!(page[4], json!([]), "no image is unavailable");
        assert!(page[3].as_str().unwrap().contains(offline_packs::PACK_IMAGE_BASE));
    }

    /// The article packs are installed without their images, truthfully.
    fn assert_without_images(&self, article_packs: usize) {
        let listed = self.packs();
        assert_eq!(listed.len(), article_packs, "{listed:?}");
        assert!(listed.iter().all(|pack| pack["kind"] == "articles"));
        let waiting: Vec<&Value> = listed
            .iter()
            .filter(|pack| pack["images_complete"] == false)
            .collect();
        assert!(!waiting.is_empty(), "{listed:?}");
        for pack in waiting {
            assert_eq!(pack["volumes"][0]["status"], "not-installed", "{pack}");
            assert_eq!(pack["text_installed"], true, "{pack}");
        }
        self.every_article_reads();
        let page = self.open_page(HYPOTENUSE.0);
        assert!(!page[4].as_array().unwrap().is_empty(), "{page}");
        assert!(page[3].as_str().unwrap().contains("foundation-image-unavailable"));
    }
}

/// The files of `folder` as "Import a folder of packs" lists them.
fn folder_files(folder: &Path) -> Vec<String> {
    offline_packs::folder_packs(folder).unwrap()
}

#[test]
fn a_finished_jobs_set_installs_from_the_builder_and_from_an_export() {
    let dir = Scratch::new("job");
    let data = dir.0.join("app-data");
    let (workspace, id) = workspace_job(&data, &dir.0);
    let desktop = Desktop::open(&data);
    // Nothing is offered before the job has finished.
    assert!(desktop.invoke("builder_job_packs", json!({ "jobId": id })).is_err());
    assert!(run(&workspace.job(&id).unwrap(), true));

    // Pack Builder › Inspect and install.
    let paths: Vec<String> = serde_json::from_value(
        desktop.invoke("builder_job_packs", json!({ "jobId": id })).unwrap(),
    )
    .unwrap();
    assert_eq!(paths.len(), 2, "an article pack and its image volume: {paths:?}");
    let (review, installed) = desktop.install(&paths);
    assert_eq!(review["packs"][0]["kind"], "images", "volumes first: {review}");
    assert_eq!(installed.unwrap().as_array().unwrap().len(), 2);
    desktop.assert_complete(2);
    desktop.every_article_reads();
    // Restart: a new app on the same data directory.
    desktop.quit();
    let desktop = Desktop::open(&data);
    desktop.assert_complete(2);
    desktop.every_article_reads();

    // The same set exported, then imported as a folder into another app.
    let export = dir.0.join("export");
    workspace.export_job(&id, &export).unwrap();
    let other = dir.0.join("other-data");
    let desktop = Desktop::open(&other);
    let (_, installed) = desktop.install(&folder_files(&export));
    assert_eq!(installed.unwrap().as_array().unwrap().len(), 2);
    desktop.assert_complete(2);
    desktop.every_article_reads();
}

#[test]
fn a_folder_of_several_article_packs_installs_restarts_and_reads() {
    let dir = Scratch::new("multi");
    let (folder, outputs) = multi_pack_set(&dir.0);
    let data = dir.0.join("app-data");
    let desktop = Desktop::open(&data);
    let (review, installed) = desktop.install(&folder_files(&folder));
    assert_eq!(review["packs"].as_array().unwrap().len(), outputs.len());
    assert_eq!(installed.unwrap().as_array().unwrap().len(), outputs.len());
    desktop.assert_complete(outputs.len());
    desktop.every_article_reads();
    desktop.quit();
    let desktop = Desktop::open(&data);
    desktop.assert_complete(outputs.len());
    desktop.every_article_reads();
}

#[test]
fn a_set_missing_its_volume_installs_its_articles_and_says_so() {
    let dir = Scratch::new("missing");
    let (folder, outputs) = multi_pack_set(&dir.0);
    let volume = outputs.iter().find(|o| o.kind == "images").unwrap();
    std::fs::remove_file(folder.join(&volume.file)).unwrap();
    let data = dir.0.join("app-data");
    let desktop = Desktop::open(&data);
    let (_, installed) = desktop.install(&folder_files(&folder));
    assert_eq!(installed.unwrap().as_array().unwrap().len(), outputs.len() - 1);
    desktop.assert_without_images(outputs.len() - 1);
    desktop.quit();
    Desktop::open(&data).assert_without_images(outputs.len() - 1);
}

#[test]
fn a_set_with_a_damaged_volume_installs_its_articles_and_refuses_the_volume() {
    let dir = Scratch::new("damaged");
    let (folder, outputs) = multi_pack_set(&dir.0);
    let volume = outputs.iter().find(|o| o.kind == "images").unwrap();
    let path = folder.join(&volume.file);
    let mut bytes = std::fs::read(&path).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&path, bytes).unwrap();

    let data = dir.0.join("app-data");
    let desktop = Desktop::open(&data);
    let (_, installed) = desktop.install(&folder_files(&folder));
    let error = installed.unwrap_err();
    assert!(error.contains(&volume.file), "{error}");
    desktop.assert_without_images(outputs.len() - 1);
    desktop.quit();
    Desktop::open(&data).assert_without_images(outputs.len() - 1);
}

#[test]
fn a_job_that_did_not_finish_offers_nothing_to_install() {
    let dir = Scratch::new("incomplete");
    let data = dir.0.join("app-data");
    let (workspace, id) = workspace_job(&data, &dir.0);
    let job = workspace.job(&id).unwrap();
    assert!(!run(&job, false), "the image downloads fail");
    let desktop = Desktop::open(&data);
    assert!(desktop.invoke("builder_job_packs", json!({ "jobId": id })).is_err());
    assert!(workspace.export_job(&id, &dir.0.join("export")).is_err());
    assert!(!dir.0.join("export").exists());
    assert!(desktop.packs().is_empty());
}
