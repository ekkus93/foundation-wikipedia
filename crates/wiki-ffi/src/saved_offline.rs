//! UX-004: the reader's Offline action. Save the article being read, with
//! every image it needs, so it opens with no connection; show whether an
//! article is in an installed pack, saved, cached or online only; remove a
//! saved article without touching images a pack owns.
//!
//! A save fetches the current revision over the app's own HTTPS client
//! (rustls, no redirects, Wikimedia hosts only), renders it and downloads
//! its images with the pack builder's pipeline (sanitised SVG, verified
//! rasters), then stores it with [`wiki_store::saved_articles`]. Nothing is
//! saved unless all of it arrived and verified.
//!
//! A page an installed pack holds is saved from the pack instead, with no
//! request ([`OfflineLibrary::save_pack_article_offline`], owner decision
//! 18b): the pack's revision, with the images that are on the device.
//!
//! In a save from Wikipedia, interactive maps are not
//! loaded; a map an installed pack (or the copy being updated) holds drawn
//! for the same place is copied into the save, with its credits (REM-014.3).

use std::sync::Arc;

use wiki_model::{Article, ArticleKey, MediaAsset, MediaDerivation};
use wiki_pack_builder::public_dump_pack::{
    attach_maps, render_dump_article, DumpMediaStore, DumpSelection,
};
use wiki_source::media_download::MediaFileTransport;
use wiki_source::online_fetch::MediaWikiTransport;
use wiki_source::online_fetch::{fetch_page_id, FetchOutcome};
use wiki_source::online_selection::NetworkState;
use wiki_source::public_dump_page_meta::PublicDumpPage;
use wiki_source::reader_document::{map_note_has_centre, stored_map_note_texts};
use wiki_store::saved_articles::{self, SaveReport, SavedArticle, SavedArticleError};

use crate::android::{DownloadObserver, LibraryError, OfflineLibrary};
use crate::online_https::WikipediaHttps;
use crate::pack_download::{Connector, DownloadError, TlsConnector};
use crate::storage;

/// Where an article is available offline, most durable first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OfflineAvailability {
    /// In the active installed pack; managed with the pack.
    PackOwned,
    /// Saved on its own with the Offline action.
    Saved,
    /// Only in the app's temporary cache, which may be cleared at any time.
    CachedOnly,
    /// Needs a connection.
    OnlineOnly,
}

/// One saved article.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SavedArticleInfo {
    pub project: String,
    pub page_id: u64,
    pub revision_id: u64,
    pub title: String,
    /// Seconds since the Unix epoch.
    pub saved_at: u64,
    pub images: u64,
    /// Measured bytes: the article record plus every image it lists.
    pub total_bytes: u64,
}

impl From<SavedArticle> for SavedArticleInfo {
    fn from(saved: SavedArticle) -> Self {
        Self {
            total_bytes: saved.total_bytes(),
            project: saved.project,
            page_id: saved.page_id,
            revision_id: saved.revision_id,
            title: saved.title,
            saved_at: saved.saved_at,
            images: saved.images,
        }
    }
}

/// The result of saving an article.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SaveOutcome {
    pub saved: SavedArticleInfo,
    /// Bytes downloaded for this save.
    pub downloaded_bytes: u64,
    /// Image bytes not stored again because a pack or another saved
    /// article already had them.
    pub shared_image_bytes: u64,
    /// The older saved revision this replaced, if any.
    pub replaced_revision: Option<u64>,
    /// Images the article uses that were not on this device, so are not in
    /// the saved copy (a save from a pack whose image volume is missing).
    pub missing_images: u64,
}

/// An article's offline status for the Offline action.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ArticleOfflineStatus {
    pub availability: OfflineAvailability,
    pub label: String,
    pub description: String,
    /// The revision an installed pack holds, if one holds this page.
    pub pack_revision: Option<u64>,
    /// The saved copy, if there is one (also when the pack holds the page).
    pub saved: Option<SavedArticleInfo>,
    /// The saved copy lacks images that are installed now, so saving it
    /// again from the pack adds them.
    pub pack_adds_images: bool,
}

/// Short label for an availability.
#[uniffi::export]
pub fn offline_availability_label(availability: OfflineAvailability) -> String {
    match availability {
        OfflineAvailability::PackOwned => "In an installed pack",
        OfflineAvailability::Saved => "Saved offline",
        OfflineAvailability::CachedOnly => "Cached only",
        OfflineAvailability::OnlineOnly => "Online only",
    }
    .to_owned()
}

/// A sentence explaining an availability.
#[uniffi::export]
pub fn offline_availability_description(availability: OfflineAvailability) -> String {
    match availability {
        OfflineAvailability::PackOwned => {
            "This article is in an installed pack and works offline. Save it to keep it \
             even if the pack is removed. Manage packs in \
             Wikipedia & Offline Data."
        }
        OfflineAvailability::Saved => {
            "You saved this article with its images; it works offline until you remove it."
        }
        OfflineAvailability::CachedOnly => {
            "A temporary copy is open, but it may be cleared at any time and its images \
             are not stored. Save it to keep it offline."
        }
        OfflineAvailability::OnlineOnly => {
            "This article needs a connection. Save it to read it offline."
        }
    }
    .to_owned()
}

impl From<SavedArticleError> for LibraryError {
    fn from(error: SavedArticleError) -> Self {
        let cause = error.storage_cause();
        match error {
            SavedArticleError::Io(_)
            | SavedArticleError::UnsafeRoot
            | SavedArticleError::TooMany => storage::failed(&cause.unwrap_or_default()),
            SavedArticleError::InvalidArticle | SavedArticleError::Damaged => {
                Self::VerificationFailed
            }
            SavedArticleError::ArticleTooComplex => Self::ArticleTooComplex,
            SavedArticleError::Media(_) => Self::MediaInvalid,
        }
    }
}

/// The app's transport for a save: counts bytes for progress and notes
/// whether any request failed on the network (as opposed to bad content).
struct Saving<'a> {
    inner: WikipediaHttps,
    downloaded: u64,
    progress: &'a dyn Fn(u64, u64),
    network_failed: bool,
}

impl Saving<'_> {
    fn count(&mut self, result: Result<Vec<u8>, DownloadError>) -> Result<Vec<u8>, DownloadError> {
        match &result {
            Ok(body) => {
                self.downloaded += body.len() as u64;
                (self.progress)(self.downloaded, 0);
            }
            Err(DownloadError::NotAllowed | DownloadError::InvalidUrl) => {}
            Err(_) => self.network_failed = true,
        }
        result
    }
}

impl MediaWikiTransport for Saving<'_> {
    type Error = DownloadError;
    fn get(&mut self, url: &str, max_bytes: usize) -> Result<Vec<u8>, Self::Error> {
        let result = self.inner.get(url, max_bytes);
        self.count(result)
    }
}

impl MediaFileTransport for Saving<'_> {
    type Error = DownloadError;
    fn get_media(
        &mut self,
        url: &str,
        accept: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, Self::Error> {
        let result = self.inner.get_media(url, accept, max_bytes);
        self.count(result)
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// Fetch the current revision of `key` with its images and save it.
/// `None` if the page does not exist.
pub(crate) fn save_online_article(
    library: &OfflineLibrary,
    connector: Arc<dyn Connector>,
    key: &ArticleKey,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    progress: &dyn Fn(u64, u64),
    saved_at: u64,
) -> Result<Option<(SaveReport, u64)>, LibraryError> {
    let _doing = storage::operation("saving an article");
    key.validate().map_err(|_| LibraryError::InvalidInput)?;
    let language = key
        .project
        .strip_suffix("wiki")
        .filter(|language| !language.is_empty())
        .ok_or(LibraryError::InvalidInput)?
        .to_owned();
    let mut transport = Saving {
        inner: WikipediaHttps::with_cancel(connector, cancelled.clone()),
        downloaded: 0,
        progress,
        network_failed: false,
    };
    let failed = |transport: &Saving<'_>| {
        if cancelled() {
            LibraryError::Cancelled
        } else if transport.network_failed {
            LibraryError::Network
        } else {
            LibraryError::VerificationFailed
        }
    };
    let current = match fetch_page_id(
        &mut transport,
        &key.project,
        key.page_id,
        NetworkState::Online,
    ) {
        Ok(FetchOutcome::Rendered(article) | FetchOutcome::CachedOnline(article)) => {
            article.revision
        }
        Ok(_) => return Err(failed(&transport)),
        Err(failure) if crate::online_https::is_missing_page(&failure) => return Ok(None),
        Err(_) => return Err(failed(&transport)),
    };
    if current.key != *key {
        return Err(LibraryError::VerificationFailed);
    }
    let selection = DumpSelection {
        page: PublicDumpPage {
            page_id: current.key.page_id,
            title: current.title.clone(),
            namespace: current.namespace,
            revision_id: current.revision_id,
            timestamp: current.timestamp.clone(),
            redirect_target: None,
        },
        aliases: Vec::new(),
        passed_over: Vec::new(),
    };
    let root = library.root.as_path();
    // Downloads wait in staging (reclaimed after a crash, like an install).
    let staging = root.join("staging");
    std::fs::create_dir_all(&staging).map_err(storage::io_failed)?;
    let downloads = staging.join(format!(
        "{}{}-{}",
        saved_articles::SAVE_DOWNLOAD_PREFIX,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos())
    ));
    let mut media = DumpMediaStore::create(&downloads)
        .map_err(|_| storage::failed("creating the image download folder"))?;
    let result = (|| {
        let mut article = render_dump_article(
            &mut transport,
            &key.project,
            &language,
            &selection,
            &mut media,
            None,
        )
        .map_err(|_| failed(&transport))?;
        keep_drawn_maps(library, &mut article, &downloads)?;
        if cancelled() {
            return Err(LibraryError::Cancelled);
        }
        // REM-008: into the library's saved store; an old-layout copy of
        // the same page (an earlier version's) goes once this one is in.
        let mut report = library
            .library
            .save_article(&article, media.path(), saved_at)?;
        if report.replaced_revision.is_none() {
            report.replaced_revision =
                saved_articles::saved_article(root, key)?.map(|old| old.revision_id);
        }
        saved_articles::remove_saved_article(root, key)?;
        Ok(Some((report, transport.downloaded)))
    })();
    let _ = std::fs::remove_dir_all(&downloads);
    result
}

/// Give the article about to be saved the drawn maps already on this
/// device (REM-014.3, owner decision 18a): a rendering from Wikipedia holds
/// only a note for each interactive map. The maps come from the installed
/// pack's copy of the page, or else from the saved copy being replaced, and
/// their bytes are written to `images` to be stored with the save.
///
/// A map is taken for a note with the same text, so the same centre and
/// zoom; a note without a centre only when the revision and every note are
/// the same. Readers pair the n-th drawn map with the n-th note, so this
/// stops at the first note nothing matches, which then keeps its note.
fn keep_drawn_maps(
    library: &OfflineLibrary,
    article: &mut Article,
    images: &std::path::Path,
) -> Result<(), LibraryError> {
    let notes = stored_map_note_texts(&article.rendered_html);
    if notes.is_empty() {
        return Ok(());
    }
    // A copy that cannot be read offers no maps; saving again is how a
    // damaged saved copy is replaced.
    let installed = library
        .find_pack_article(&article.key)
        .ok()
        .flatten()
        .map(|(article, _, _)| article);
    let saved = library.saved_copy(&article.key).ok().flatten();
    let sources: Vec<(&Article, Vec<&str>, Vec<&MediaAsset>)> = [&installed, &saved]
        .into_iter()
        .flatten()
        .map(|source| {
            let maps = source
                .media
                .iter()
                .filter(|asset| asset.derivation == Some(MediaDerivation::RenderedMap))
                .collect();
            (source, stored_map_note_texts(&source.rendered_html), maps)
        })
        .collect();
    let mut kept = Vec::new();
    for (n, note) in notes.iter().enumerate() {
        // Which of the notes with this text it is.
        let nth = notes[..n].iter().filter(|other| *other == note).count();
        let found = sources.iter().find_map(|(source, theirs, maps)| {
            let unchanged =
                source.revision.revision_id == article.revision.revision_id && *theirs == notes;
            if !unchanged && !map_note_has_centre(note) {
                return None;
            }
            let (at, _) = theirs
                .iter()
                .enumerate()
                .filter(|(_, other)| *other == note)
                .nth(nth)?;
            let asset = *maps.get(at)?;
            // Missing with its image volume: try the other copy.
            let image = library.read_image(asset.sha256.clone()?).ok().flatten()?;
            Some((asset.clone(), image.bytes))
        });
        let Some((asset, bytes)) = found else {
            break;
        };
        let name = asset.sha256.as_deref().unwrap_or_default();
        std::fs::write(images.join(name), bytes).map_err(storage::io_failed)?;
        kept.push(asset);
    }
    attach_maps(article, kept).map_err(|_| LibraryError::VerificationFailed)
}

#[uniffi::export]
impl OfflineLibrary {
    /// Whether an article is in an installed pack, saved, cached or online
    /// only. `cached_online` is the app's own knowledge that it holds a
    /// temporary copy (the desktop's in-memory cache).
    pub fn article_offline_status(
        &self,
        project: String,
        page_id: u64,
        cached_online: bool,
    ) -> Result<ArticleOfflineStatus, LibraryError> {
        let _doing = storage::operation("checking a saved article");
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        let pack_revision = match self.find_pack_article(&key) {
            Ok(found) => found.map(|(article, _, _)| article.revision.revision_id),
            Err(LibraryError::NotInstalled) => None,
            Err(error) => return Err(error),
        };
        let saved = self.saved_info(&key)?;
        let pack_adds_images = pack_revision.is_some() && self.library.saved_images_to_add(&key)?;
        let availability = if pack_revision.is_some() {
            OfflineAvailability::PackOwned
        } else if saved.is_some() {
            OfflineAvailability::Saved
        } else if cached_online {
            OfflineAvailability::CachedOnly
        } else {
            OfflineAvailability::OnlineOnly
        };
        Ok(ArticleOfflineStatus {
            availability,
            label: offline_availability_label(availability),
            description: offline_availability_description(availability),
            pack_revision,
            saved,
            pack_adds_images,
        })
    }

    /// Save the current revision of an article with all its images. Needs
    /// a connection; the app must not call it in Work offline mode.
    /// `observer.progress(done, 0)` reports bytes downloaded so far (the
    /// total is not known until the article is rendered); cancelling
    /// leaves any earlier saved copy as it was. `None` if the page does
    /// not exist.
    pub fn save_article_offline(
        &self,
        project: String,
        page_id: u64,
        observer: Arc<dyn DownloadObserver>,
    ) -> Result<Option<SaveOutcome>, LibraryError> {
        let _doing = storage::operation("saving an article");
        let connector = TlsConnector::platform().map_err(|_| LibraryError::Network)?;
        self.save_article_offline_with(Arc::new(connector), project, page_id, observer)
    }

    /// Save the installed pack's copy of an article, with no connection
    /// (owner decision 18b). `None` if no installed pack holds the page.
    pub fn save_pack_article_offline(
        &self,
        project: String,
        page_id: u64,
    ) -> Result<Option<SaveOutcome>, LibraryError> {
        let _doing = storage::operation("saving an article");
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        // Move an earlier version's saves in first, so the copy replaced
        // here is the library's own and its images can be listed.
        if self.library.old_saves_remain()? {
            self.library.migrate_saved(&|| false, &mut |_| {})?;
        }
        let Some(mut report) = self.library.save_pack_article(&key, now())? else {
            return Ok(None);
        };
        if report.replaced_revision.is_none() && self.library.old_saves_remain()? {
            report.replaced_revision =
                saved_articles::saved_article(&self.root, &key)?.map(|old| old.revision_id);
        }
        saved_articles::remove_saved_article(&self.root, &key)?;
        Ok(Some(SaveOutcome {
            saved: report.saved.into(),
            downloaded_bytes: 0,
            shared_image_bytes: report.shared_image_bytes,
            replaced_revision: report.replaced_revision,
            missing_images: report.missing_images,
        }))
    }

    /// Remove a saved article. Images an installed pack or another saved
    /// article lists are kept. Returns whether it was saved.
    pub fn remove_saved_article(
        &self,
        project: String,
        page_id: u64,
    ) -> Result<bool, LibraryError> {
        let _doing = storage::operation("removing a saved article");
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        let in_library = self.library.remove_saved_article(&key)?;
        // An earlier version's copy not moved in yet.
        let old = self.library.old_saves_remain()?
            && saved_articles::remove_saved_article(&self.root, &key)?;
        Ok(in_library || old)
    }

    /// Every saved article.
    pub fn list_saved_articles(&self) -> Result<Vec<SavedArticleInfo>, LibraryError> {
        let _doing = storage::operation("listing saved articles");
        let mut saved = self.library.saved_articles()?;
        if self.library.old_saves_remain()? {
            for old in saved_articles::list_saved_articles(&self.root)? {
                if !saved
                    .iter()
                    .any(|s| s.project == old.project && s.page_id == old.page_id)
                {
                    saved.push(old);
                }
            }
            saved.sort_by(|a, b| (&a.project, a.page_id).cmp(&(&b.project, b.page_id)));
        }
        Ok(saved.into_iter().map(SavedArticleInfo::from).collect())
    }
}

impl OfflineLibrary {
    /// The saved copy itself, from the library's store or an earlier
    /// version's folder.
    pub(crate) fn saved_copy(&self, key: &ArticleKey) -> Result<Option<Article>, LibraryError> {
        let _doing = storage::operation("reading a saved article");
        Ok(match self.library.open_saved_article(key)? {
            Some(article) => Some(article),
            None if self.library.old_saves_remain()? => {
                saved_articles::open_saved_article(&self.root, key)?
            }
            None => None,
        })
    }

    /// The saved copy's description: the library's store, or else an
    /// earlier version's folder not moved in yet (REM-008).
    fn saved_info(&self, key: &ArticleKey) -> Result<Option<SavedArticleInfo>, LibraryError> {
        let _doing = storage::operation("reading a saved article");
        if let Some(saved) = self.library.saved_article(key)? {
            return Ok(Some(saved.into()));
        }
        if self.library.old_saves_remain()? {
            return Ok(saved_articles::saved_article(&self.root, key)?.map(SavedArticleInfo::from));
        }
        Ok(None)
    }
}

impl OfflineLibrary {
    pub fn save_article_offline_with(
        &self,
        connector: Arc<dyn Connector>,
        project: String,
        page_id: u64,
        observer: Arc<dyn DownloadObserver>,
    ) -> Result<Option<SaveOutcome>, LibraryError> {
        let key = ArticleKey { project, page_id };
        let watcher = observer.clone();
        let outcome = save_online_article(
            self,
            connector,
            &key,
            Arc::new(move || watcher.is_cancelled()),
            &|done, total| observer.progress(done, total),
            now(),
        )?;
        Ok(outcome.map(|(report, downloaded_bytes)| SaveOutcome {
            saved: report.saved.into(),
            downloaded_bytes,
            shared_image_bytes: report.shared_image_bytes,
            replaced_revision: report.replaced_revision,
            missing_images: report.missing_images,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_download::tests::{fake_server, ok};
    use sha2::Digest;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use wiki_model::{MediaAsset, MediaDerivation};
    use wiki_pack_builder::map_render::{MAP_CREATOR_OSM, MAP_LICENSE_OSM};
    use wiki_pack_builder::public_dump_pack::attach_maps;
    use wiki_pack_builder::v2_pack::{article_pack, image_volume, PackLabel};
    use wiki_pack_format::manifest::{Origin, SourceKind, SourceSnapshot};

    const PARSE: &str =
        include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.parse.json");
    const IMAGES: &str =
        include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.images.json");
    const METADATA: &str = r#"{"batchcomplete":true,"query":{"pages":[{"pageid":251366,"ns":0,"title":"Hypotenuse","revisions":[{"revid":1383416967,"parentid":1,"timestamp":"2026-11-02T15:48:37Z"}]}]}}"#;
    const PAGE: u64 = 251366;

    #[derive(Default)]
    struct Observer {
        cancel: AtomicBool,
        last: AtomicU64,
    }
    impl DownloadObserver for Observer {
        fn progress(&self, done: u64, _total: u64) {
            assert!(done >= self.last.swap(done, Ordering::SeqCst));
        }
        fn is_cancelled(&self) -> bool {
            self.cancel.load(Ordering::SeqCst)
        }
    }

    /// Wikipedia and its media hosts, replaying the recorded Hypotenuse
    /// replies. SVG originals are the committed files; renderings are
    /// 1×1 PNG headers made unique by their URL. `media_status` other
    /// than 200 answers every media request with that status.
    fn wikipedia(media_status: u16) -> Arc<dyn Connector> {
        wikipedia_serving(media_status, PARSE.to_owned())
    }

    /// [`wikipedia`] answering `parse` for the rendered article.
    fn wikipedia_serving(media_status: u16, parse: String) -> Arc<dyn Connector> {
        wikipedia_replacing(media_status, parse, IMAGES.to_owned(), None)
    }

    /// [`wikipedia_serving`] with `images` as the image metadata and, if
    /// given, other bytes for one SVG original (its file name).
    fn wikipedia_replacing(
        media_status: u16,
        parse: String,
        images: String,
        original: Option<(&'static str, Vec<u8>)>,
    ) -> Arc<dyn Connector> {
        let server = fake_server(
            vec![
                "en.wikipedia.org".into(),
                "upload.wikimedia.org".into(),
                "thumb.wikimedia.org".into(),
            ],
            move |sni, head| {
                let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                if sni == "en.wikipedia.org" {
                    return ok(if path.contains("prop=revisions") {
                        METADATA.as_bytes()
                    } else if path.contains("action=parse") {
                        parse.as_bytes()
                    } else if path.contains("prop=imageinfo") {
                        images.as_bytes()
                    } else {
                        panic!("unexpected request {path}")
                    });
                }
                if media_status != 200 {
                    return format!("HTTP/1.1 {media_status} No\r\nContent-Length: 0\r\n\r\n")
                        .into_bytes();
                }
                if head.contains("\r\nAccept: image/svg+xml\r\n") {
                    let name = path.rsplit('/').next().unwrap();
                    if let Some((_, bytes)) = original.as_ref().filter(|(file, _)| *file == name) {
                        return ok(bytes);
                    }
                    return ok(&std::fs::read(
                        Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("../../fixtures/wikimedia/commonswiki")
                            .join(name),
                    )
                    .unwrap());
                }
                let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01".to_vec();
                png.extend_from_slice(path.as_bytes());
                ok(&png)
            },
        );
        Arc::new(server.connector)
    }

    fn library(label: &str) -> (std::path::PathBuf, Arc<OfflineLibrary>) {
        let dir = std::env::temp_dir().join(format!(
            "wiki-ffi-saved-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        (dir, library)
    }

    fn status(library: &OfflineLibrary, cached: bool) -> ArticleOfflineStatus {
        library
            .article_offline_status("enwiki".into(), PAGE, cached)
            .unwrap()
    }

    fn residue(dir: &Path) -> usize {
        std::fs::read_dir(dir.join("staging")).unwrap().count()
    }

    /// REM-014.3: a save from Wikipedia of an article whose SVG diagram only
    /// wraps one PNG keeps that PNG, with the SVG file's creator, licence and
    /// source and where the picture came from.
    #[test]
    fn a_save_from_wikipedia_credits_a_png_taken_out_of_an_svg() {
        use base64::Engine;
        const PNG: &[u8] =
            include_bytes!("../../../fixtures/wikimedia/commonswiki/rem014/Coxeter_circles.png");
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><image width=\"296\" height=\"286\" \
             href=\"data:image/png;base64,{}\"/></svg>",
            base64::engine::general_purpose::STANDARD.encode(PNG)
        )
        .into_bytes();
        let mut images: serde_json::Value = serde_json::from_str(IMAGES).unwrap();
        for file in images["query"]["pages"].as_array_mut().unwrap() {
            if file["title"] == "File:Pythagorean.svg" {
                file["imageinfo"][0]["size"] = svg.len().into();
                file["imageinfo"][0]["sha1"] = format!("{:x}", sha1::Sha1::digest(&svg)).into();
            }
        }
        let connector = wikipedia_replacing(
            200,
            PARSE.to_owned(),
            images.to_string(),
            Some(("Pythagorean.svg", svg)),
        );
        let (dir, library) = library("rem014-3-embedded-png");
        library
            .save_article_offline_with(
                connector,
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default()),
            )
            .unwrap()
            .unwrap();
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        let credit = page
            .attribution_html
            .split("<li>")
            .find(|item| item.starts_with("<strong>Pythagorean.svg</strong>"))
            .unwrap()
            .split("</li>")
            .next()
            .unwrap();
        assert!(
            credit.contains(wiki_source::attribution::derivation_note(
                MediaDerivation::EmbeddedPng
            )),
            "{credit}"
        );
        assert!(credit.contains("/wiki/File:Pythagorean.svg\""), "{credit}");
        assert!(!credit.contains("licence not stated"), "{credit}");
        assert!(!credit.contains("Creator not stated"), "{credit}");
        let stored = library
            .read_image(page.images["Pythagorean.svg"].clone())
            .unwrap()
            .unwrap();
        assert_eq!(
            (stored.mime.as_str(), stored.bytes.as_slice()),
            ("image/png", PNG)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_article_opens_by_its_exact_title_with_no_pack_installed() {
        // Found on the desktop (2026-12-23): search found a saved article,
        // but "Open exact title" said it was not in the installed pack.
        let (_dir, library) = library("saved-title");
        assert!(library
            .open_reader_title("enwiki".into(), "Hypotenuse".into(), false)
            .unwrap()
            .is_none());
        let observer = Arc::new(Observer::default());
        library
            .save_article_offline_with(wikipedia(200), "enwiki".into(), PAGE, observer)
            .unwrap()
            .unwrap();
        for title in ["Hypotenuse", "hypotenuse"] {
            let page = library
                .open_reader_title("enwiki".into(), title.into(), false)
                .unwrap()
                .unwrap_or_else(|| panic!("{title:?} should open the saved copy"));
            assert_eq!(page.page_id, PAGE);
            assert_eq!(page.revision_id, 1383416967);
        }
        // Only the exact title, and only in its own edition.
        for (project, title) in [
            ("enwiki", "Hypotenuses"),
            ("enwiki", "Hypo"),
            ("dewiki", "Hypotenuse"),
        ] {
            assert!(
                library
                    .open_reader_title(project.into(), title.into(), false)
                    .unwrap()
                    .is_none(),
                "{project} {title}"
            );
        }
        // Removed, it no longer opens.
        library.remove_saved_article("enwiki".into(), PAGE).unwrap();
        assert!(library
            .open_reader_title("enwiki".into(), "Hypotenuse".into(), false)
            .unwrap()
            .is_none());
    }

    #[test]
    fn a_saved_article_opens_offline_with_its_images_until_it_is_removed() {
        let (dir, library) = library("roundtrip");
        assert_eq!(
            status(&library, false).availability,
            OfflineAvailability::OnlineOnly
        );
        assert_eq!(
            status(&library, true).availability,
            OfflineAvailability::CachedOnly
        );
        assert_eq!(status(&library, true).label, "Cached only");

        let observer = Arc::new(Observer::default());
        let outcome = library
            .save_article_offline_with(wikipedia(200), "enwiki".into(), PAGE, observer.clone())
            .unwrap()
            .unwrap();
        assert_eq!(outcome.saved.revision_id, 1383416967);
        assert_eq!(outcome.saved.title, "Hypotenuse");
        assert!(outcome.saved.images >= 3, "{outcome:?}");
        assert!(outcome.saved.total_bytes > 0);
        assert!(outcome.downloaded_bytes >= outcome.saved.total_bytes / 2);
        assert_eq!(
            observer.last.load(Ordering::SeqCst),
            outcome.downloaded_bytes
        );
        assert_eq!(outcome.replaced_revision, None);
        assert_eq!(residue(&dir), 0);

        let saved = status(&library, false);
        assert_eq!(saved.availability, OfflineAvailability::Saved);
        assert_eq!(saved.saved.as_ref(), Some(&outcome.saved));
        assert_eq!(saved.pack_revision, None);
        assert_eq!(
            library.list_saved_articles().unwrap(),
            vec![outcome.saved.clone()]
        );

        // A restart with no network: everything comes from disk.
        drop(library);
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        let page = library
            .open_reader_page("enwiki".into(), PAGE, false)
            .unwrap()
            .unwrap();
        assert_eq!(page.revision_id, 1383416967);
        assert!(page.document.contains("hypotenuse"));
        let display = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert!(display.attribution_html.contains("CC BY-SA 4.0"));
        assert!(!display.html.to_lowercase().contains("<script"));
        assert_eq!(display.images.len() as u64, outcome.saved.images);
        for sha256 in display.images.values() {
            let image = library.read_image(sha256.clone()).unwrap().unwrap();
            assert!(image.mime.starts_with("image/"));
        }

        // Found by offline search with no pack installed.
        let hits = library.search("hypot".into(), 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].page_id, hits[0].revision_id), (PAGE, 1383416967));
        assert!(library
            .search("hypotenuse side".into(), 10)
            .unwrap()
            .is_empty());
        assert!(library.search("unrelated".into(), 10).unwrap().is_empty());

        assert!(library.remove_saved_article("enwiki".into(), PAGE).unwrap());
        // Nothing left to find it in: no results (not an error).
        assert!(library.search("hypot".into(), 10).unwrap().is_empty());
        assert!(!library.remove_saved_article("enwiki".into(), PAGE).unwrap());
        assert_eq!(
            status(&library, false).availability,
            OfflineAvailability::OnlineOnly
        );
        assert_eq!(
            library
                .open_reader_page("enwiki".into(), PAGE, false)
                .unwrap(),
            None
        );
        for sha256 in display.images.values() {
            assert_eq!(library.read_image(sha256.clone()).unwrap(), None);
        }
        // Its bytes were reclaimed from the library's saved store (REM-008).
        let left: usize = std::fs::read_dir(dir.join("library").join("saved-objects"))
            .unwrap()
            .map(|prefix| std::fs::read_dir(prefix.unwrap().path()).unwrap().count())
            .sum();
        assert_eq!(left, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Make the Hypotenuse save in the per-folder layout earlier versions
    /// wrote (`saved/<project>.<page_id>/`, images in `shared-images/`),
    /// whatever layout the current save flow uses. Returns what the reader
    /// listed for it and its images.
    fn old_layout_save(
        dir: &Path,
        library: &OfflineLibrary,
        saved_at: u64,
    ) -> (SavedArticleInfo, Vec<(String, Vec<u8>)>) {
        library
            .save_article_offline_with(
                wikipedia(200),
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default()),
            )
            .unwrap()
            .unwrap();
        let key = ArticleKey {
            project: "enwiki".into(),
            page_id: PAGE,
        };
        let (article, _, _) = library.open_article_with_source(&key).unwrap().unwrap();
        let images = saved_images(library);
        assert!(library.remove_saved_article("enwiki".into(), PAGE).unwrap());
        let files = dir.join("old-layout-images");
        std::fs::create_dir_all(&files).unwrap();
        for (sha256, bytes) in &images {
            std::fs::write(files.join(sha256), bytes).unwrap();
        }
        saved_articles::save_article(dir, &article, &files, saved_at).unwrap();
        std::fs::remove_dir_all(files).unwrap();
        let info = saved_articles::saved_article(dir, &key)
            .unwrap()
            .map(SavedArticleInfo::from)
            .unwrap();
        (info, images)
    }

    /// REM-008.2 (R-008): a save in the old per-folder layout moves into the
    /// library's indexed store when the library opens. Its revision, save
    /// time, title, sizes and image bytes are unchanged, its images are
    /// found by the library's indexed lookup (no walk of saved folders), and
    /// the old folder is gone.
    #[test]
    fn an_old_layout_save_moves_into_the_librarys_indexed_store() {
        let (dir, library) = library("rem008-migrate");
        let (before, images) = old_layout_save(&dir, &library, 1_700_000_000);
        drop(library);

        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        assert!(
            !dir.join("saved").join(format!("enwiki.{PAGE}")).exists(),
            "the old saved folder is still there after reopening"
        );
        for (sha256, bytes) in &images {
            let found = library.library.image(sha256).unwrap();
            assert_eq!(
                found.map(|(_, found)| found).as_ref(),
                Some(bytes),
                "the library's indexed lookup does not find saved image {sha256}"
            );
        }
        assert_eq!(library.list_saved_articles().unwrap(), vec![before.clone()]);
        assert_eq!(saved_images(&library), images);
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert_eq!(page.revision_id, before.revision_id);
        assert!(page.attribution_html.contains("CC BY-SA 4.0"));
        assert_eq!(library.search("hypot".into(), 10).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// REM-008.4: an app killed while the migration was deleting a moved
    /// save's old folder, with `saved.json` gone and the rest not. The next
    /// open finishes the deletion; search and the saved list keep working.
    #[test]
    fn a_half_removed_old_folder_does_not_break_search_or_the_saved_list() {
        let (dir, library) = library("rem008-half-removed");
        let (before, images) = old_layout_save(&dir, &library, 1_700_000_000);
        drop(library);
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        drop(library);
        let folder = dir.join("saved").join(format!("enwiki.{PAGE}"));
        std::fs::create_dir_all(folder.join("media")).unwrap();

        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(library.search("hypot".into(), 10).unwrap().len(), 1);
        assert_eq!(library.list_saved_articles().unwrap(), vec![before]);
        assert_eq!(saved_images(&library), images);
        assert!(!folder.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How often `needle` occurs in `haystack`.
    fn occurrences(haystack: &str, needle: &str) -> usize {
        haystack.matches(needle).count()
    }

    /// REM-014.3 (R-014): a real science/maths article saved offline keeps
    /// what makes it readable: every formula, figure caption and reference
    /// the recorded rendering has, and a creator, licence and source for
    /// every image, shown in the reader and its credits.
    #[test]
    fn a_saved_article_keeps_its_formulas_captions_references_and_image_credits() {
        let (dir, library) = library("rem014-3-save");
        library
            .save_article_offline_with(
                wikipedia(200),
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default()),
            )
            .unwrap()
            .unwrap();
        let key = ArticleKey {
            project: "enwiki".into(),
            page_id: PAGE,
        };
        let (article, _, _) = library.open_article_with_source(&key).unwrap().unwrap();
        let recorded: serde_json::Value = serde_json::from_str(PARSE).unwrap();
        let source = recorded["parse"]["text"].as_str().unwrap();
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        let footnotes = |html: &str| -> std::collections::BTreeSet<String> {
            html.split("cite_note-")
                .skip(1)
                .map(|rest| {
                    rest.chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                        .collect()
                })
                .collect()
        };
        assert!(!footnotes(source).is_empty(), "the fixture has no footnote");
        assert_eq!(
            footnotes(&page.html),
            footnotes(source),
            "a footnote was lost or invented between the recorded rendering and the saved reader page"
        );
        for (what, needle) in [("formula", "<math"), ("figure caption", "<figcaption")] {
            let expected = occurrences(source, needle);
            assert!(expected > 0, "the fixture has no {what}");
            assert_eq!(
                occurrences(&page.html, needle),
                expected,
                "a {what} was lost between the recorded rendering and the saved reader page"
            );
        }
        assert!(
            page.html.contains("mw-references"),
            "the reference list was lost"
        );
        assert!(!article.references.is_empty() || page.html.contains("reference-text"));
        assert!(article.media.len() >= 3, "{:?}", article.media);
        for media in &article.media {
            assert!(!media.creator.trim().is_empty(), "no creator: {media:?}");
            assert!(!media.license.trim().is_empty(), "no licence: {media:?}");
            assert!(
                media.source_url.starts_with("https://"),
                "no source: {media:?}"
            );
            let file = media.source_url.rsplit('/').next().unwrap();
            assert!(
                page.attribution_html.contains(&media.license),
                "the credits do not show {file}'s licence"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// REM-014.4: a saved article's stored page reaches nothing when read.
    /// Whatever its stored HTML names (remote images, stylesheets, scripts,
    /// frames, `srcset`, CSS `url()`), the reader document keeps no remote
    /// address and draws its figures only from the library.
    #[test]
    fn a_saved_articles_stored_page_loads_nothing_remote_when_read() {
        let (dir, library) = library("rem014-4-remote");
        library
            .save_article_offline_with(
                wikipedia(200),
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default()),
            )
            .unwrap()
            .unwrap();
        let key = ArticleKey {
            project: "enwiki".into(),
            page_id: PAGE,
        };
        let mut article = library.library.open_saved_article(&key).unwrap().unwrap();
        article.rendered_html.push_str(concat!(
            "<p><img src=\"https://upload.wikimedia.org/wikipedia/commons/x/xy/Remote.png\" ",
            "srcset=\"https://evil.example/2x.png 2x\" alt=\"remote\"></p>",
            "<link rel=\"stylesheet\" href=\"https://evil.example/s.css\">",
            "<style>p{background:url(https://evil.example/bg.png)}</style>",
            "<p style=\"background:url(https://evil.example/inline.png)\">styled</p>",
            "<script src=\"https://evil.example/x.js\"></script>",
            "<iframe src=\"https://evil.example/frame\"></iframe>",
            "<object data=\"https://evil.example/o.swf\"></object>",
            "<video src=\"https://evil.example/v.webm\" poster=\"https://evil.example/p.jpg\"></video>",
        ));
        let images = dir.join("rem014-4-images");
        std::fs::create_dir_all(&images).unwrap();
        for (sha256, bytes) in saved_images(&library) {
            std::fs::write(images.join(sha256), bytes).unwrap();
        }
        library.library.save_article(&article, &images, 2).unwrap();
        std::fs::remove_dir_all(&images).unwrap();

        let reader = library
            .open_reader_page("enwiki".into(), PAGE, false)
            .unwrap()
            .unwrap();
        let document = &reader.document;
        assert!(document.contains("styled"), "the saved text is missing");
        assert!(
            document.contains("src=\"https://foundation.invalid/media/"),
            "the saved figures are not drawn from the library"
        );
        for remote in [
            "evil.example",
            "upload.wikimedia.org",
            "thumb.wikimedia.org",
            "srcset",
            "<script src",
            "<iframe",
            "<object",
            "<video",
            "<link",
        ] {
            assert!(
                !document.contains(remote),
                "{remote} survived in the saved page"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// REM-014.3 (R-014): moving an old-layout save into the library changes
    /// nothing in the article: formulas, captions, references and every
    /// image credit (creator, licence, source, derivation) are identical.
    #[test]
    fn migrating_an_old_save_keeps_the_article_and_its_credits_identical() {
        let (dir, library) = library("rem014-3-migrate");
        let key = ArticleKey {
            project: "enwiki".into(),
            page_id: PAGE,
        };
        let (_, images) = old_layout_save(&dir, &library, 1_700_000_000);
        let before = saved_articles::open_saved_article(&dir, &key)
            .unwrap()
            .expect("the old-layout save reads");
        let before_page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        drop(library);

        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        let (after, _, _) = library.open_article_with_source(&key).unwrap().unwrap();
        assert!(before.rendered_html.contains("<math"));
        assert!(before.media.iter().all(|media| !media.creator.is_empty()));
        assert_eq!(
            after.media, before.media,
            "an image credit changed in migration"
        );
        assert_eq!(after.references, before.references);
        assert_eq!(after.rendered_html, before.rendered_html);
        assert_eq!(after, before);
        let after_page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert_eq!(after_page.attribution_html, before_page.attribution_html);
        assert_eq!(after_page.html, before_page.html);
        assert_eq!(saved_images(&library), images);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every image of the saved article, by SHA-256, as the reader gets it.
    fn saved_images(library: &OfflineLibrary) -> Vec<(String, Vec<u8>)> {
        saved_images_of(library, PAGE)
    }

    fn saved_images_of(library: &OfflineLibrary, page_id: u64) -> Vec<(String, Vec<u8>)> {
        let page = library
            .open_page("enwiki".into(), page_id)
            .unwrap()
            .unwrap();
        assert!(!page.images.is_empty());
        let mut images: Vec<_> = page
            .images
            .values()
            .map(|sha256| {
                let image = library.read_image(sha256.clone()).unwrap();
                (sha256.clone(), image.expect("saved image readable").bytes)
            })
            .collect();
        images.sort();
        images
    }

    /// Lay out an old (before ADR 0012) installed pack in `dir`: its
    /// snapshot lists `shared` (an image a save also has) and one image only
    /// it has. Returns the old-only image's path.
    fn old_pack_beside(dir: &Path, shared: &str) -> std::path::PathBuf {
        use sha2::{Digest, Sha256};
        use wiki_store::pack_media::{encode_media_index, PackImage};
        let only = b"\x89PNG\r\n\x1a\nold pack only".to_vec();
        let only_sha = format!("{:x}", Sha256::digest(&only));
        let only_path = dir
            .join("shared-images")
            .join(&only_sha[..2])
            .join(&only_sha);
        std::fs::create_dir_all(only_path.parent().unwrap()).unwrap();
        std::fs::write(&only_path, &only).unwrap();
        let shared_bytes =
            std::fs::metadata(dir.join("shared-images").join(&shared[..2]).join(shared))
                .unwrap()
                .len();
        let index = encode_media_index(&[
            PackImage {
                sha256: only_sha,
                mime: "image/png".into(),
                bytes: only.len() as u64,
            },
            PackImage {
                sha256: shared.to_owned(),
                mime: "image/png".into(),
                bytes: shared_bytes,
            },
        ])
        .unwrap();
        let media = dir.join("snapshots").join("old-pack").join("media");
        std::fs::create_dir_all(&media).unwrap();
        std::fs::write(media.join("index.json"), index).unwrap();
        std::fs::write(dir.join("current"), b"old-pack").unwrap();
        std::fs::create_dir_all(dir.join("verified")).unwrap();
        only_path
    }

    /// Save a second article, `page_id`, with every image of the saved
    /// Hypotenuse: two saved articles sharing all their images.
    fn save_a_copy(dir: &Path, library: &OfflineLibrary, page_id: u64) {
        let key = ArticleKey {
            project: "enwiki".into(),
            page_id,
        };
        let mut article = saved_articles::open_saved_article(
            dir,
            &ArticleKey {
                project: "enwiki".into(),
                page_id: PAGE,
            },
        )
        .unwrap()
        .unwrap();
        article.key = key;
        article.title = format!("Hypotenuse copy {page_id}");
        article.display_title = article.title.clone();
        let images = dir.join(format!("copy-images-{page_id}"));
        std::fs::create_dir_all(&images).unwrap();
        for (sha256, bytes) in saved_images(library) {
            std::fs::write(images.join(sha256), bytes).unwrap();
        }
        saved_articles::save_article(dir, &article, &images, 1).unwrap();
        std::fs::remove_dir_all(images).unwrap();
    }

    #[test]
    fn removing_old_packs_keeps_images_several_saved_articles_share() {
        let (dir, library) = library("legacy-several");
        // An earlier version's save, before it is moved in (REM-008).
        old_layout_save(&dir, &library, 1);
        save_a_copy(&dir, &library, 2);
        let before = saved_images(&library);
        assert_eq!(saved_images_of(&library, 2), before);
        let only = old_pack_beside(&dir, &before[0].0);
        library.remove_legacy_packs().unwrap();
        assert!(!only.exists());
        // Removing one save keeps every image the other still lists.
        assert!(library.remove_saved_article("enwiki".into(), PAGE).unwrap());
        drop(library);
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(saved_images_of(&library, 2), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_a_saved_article_while_old_packs_are_removed_keeps_the_others() {
        let (dir, library) = library("legacy-remove-race");
        // An earlier version's save, before it is moved in (REM-008).
        old_layout_save(&dir, &library, 1);
        save_a_copy(&dir, &library, 2);
        let before = saved_images(&library);
        old_pack_beside(&dir, &before[0].0);
        let remover = {
            let library = library.clone();
            std::thread::spawn(move || library.remove_saved_article("enwiki".into(), PAGE).unwrap())
        };
        while !remover.is_finished() {
            library.remove_legacy_packs().unwrap();
        }
        assert!(remover.join().unwrap());
        library.remove_legacy_packs().unwrap();
        assert!(!library.has_legacy_packs());
        drop(library);
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(library.open_page("enwiki".into(), PAGE).unwrap(), None);
        assert_eq!(saved_images_of(&library, 2), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_old_packs_keeps_a_saved_only_librarys_images() {
        // REM-001 (F01): saving makes the folders the old store used; they
        // are not old packs, and removing old packs must not take the
        // saved article's images with them.
        let (dir, library) = library("legacy-saved-only");
        // An earlier version's save, before it is moved in (REM-008).
        old_layout_save(&dir, &library, 1);
        let before = saved_images(&library);
        assert!(!library.has_legacy_packs());
        assert_eq!(
            wiki_store::legacy_store::legacy_store_bytes(&dir, 100_000),
            0
        );
        library.remove_legacy_packs().unwrap();
        drop(library);
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(saved_images(&library), before);
        assert!(!library.has_legacy_packs());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_old_packs_frees_only_what_no_saved_article_uses() {
        let (dir, library) = library("legacy-mixed");
        // An earlier version's save, before it is moved in (REM-008).
        old_layout_save(&dir, &library, 1);
        let before = saved_images(&library);
        let credits = library
            .open_page("enwiki".into(), PAGE)
            .unwrap()
            .unwrap()
            .attribution_html;
        // Personal state, even when kept in the same data directory.
        let state =
            crate::reader_state::ReaderState::new(dir.to_string_lossy().into_owned()).unwrap();
        assert!(state
            .toggle_bookmark("enwiki".into(), PAGE, 1383416967, None)
            .unwrap());
        state
            .record_visit("enwiki".into(), PAGE, 1383416967, None)
            .unwrap();
        drop(state);
        let only = old_pack_beside(&dir, &before[0].0);
        assert!(library.has_legacy_packs());
        // Counted as old: the old pack's index, its own image and pointer;
        // not the image it shares with the saved article.
        let index = dir.join("snapshots/old-pack/media/index.json");
        let freed = std::fs::metadata(&index).unwrap().len()
            + std::fs::metadata(&only).unwrap().len()
            + std::fs::metadata(dir.join("current")).unwrap().len();
        assert_eq!(
            wiki_store::legacy_store::legacy_store_bytes(&dir, 100_000),
            freed
        );
        library.remove_legacy_packs().unwrap();
        assert!(!library.has_legacy_packs());
        assert!(!only.exists(), "the old pack's own image is freed");
        for gone in ["snapshots", "current", "verified"] {
            assert!(!dir.join(gone).exists(), "{gone}");
        }
        drop(library);
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(saved_images(&library), before);
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert_eq!(page.attribution_html, credits);
        assert_eq!(library.list_saved_articles().unwrap().len(), 1);
        let state =
            crate::reader_state::ReaderState::new(dir.to_string_lossy().into_owned()).unwrap();
        assert!(state.is_bookmarked("enwiki".into(), PAGE).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_saved_ownership_stops_removal_until_it_is_readable() {
        let (dir, library) = library("legacy-unreadable");
        // An earlier version's save, before it is moved in (REM-008).
        old_layout_save(&dir, &library, 1);
        let before = saved_images(&library);
        let only = old_pack_beside(&dir, &before[0].0);
        let index = dir
            .join("saved")
            .join(format!("enwiki.{PAGE}"))
            .join("media")
            .join("index.json");
        let good = std::fs::read(&index).unwrap();
        std::fs::write(&index, b"{not an index").unwrap();
        assert!(library.remove_legacy_packs().is_err());
        // No image whose owner could not be read was deleted, and the old
        // packs are still offered for removal.
        for (sha256, _) in &before {
            assert!(dir
                .join("shared-images")
                .join(&sha256[..2])
                .join(sha256)
                .exists());
        }
        assert!(library.has_legacy_packs());
        // Readable again: the retry finishes the job.
        std::fs::write(&index, good).unwrap();
        library.remove_legacy_packs().unwrap();
        assert!(!library.has_legacy_packs());
        assert!(!only.exists());
        assert_eq!(saved_images(&library), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_removal_stopped_partway_is_offered_again_and_finishes() {
        let (dir, library) = library("legacy-interrupted");
        // An earlier version's save, before it is moved in (REM-008).
        old_layout_save(&dir, &library, 1);
        let before = saved_images(&library);
        let only = old_pack_beside(&dir, &before[0].0);
        // As a removal killed after deleting the old store's entries and
        // snapshots, before freeing their images, leaves it.
        std::fs::write(dir.join("staging/.legacy-removal"), b"").unwrap();
        for gone in ["snapshots/old-pack", "verified"] {
            std::fs::remove_dir_all(dir.join(gone)).unwrap();
        }
        std::fs::remove_file(dir.join("current")).unwrap();
        drop(library);
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        assert!(library.has_legacy_packs());
        assert!(only.exists());
        library.remove_legacy_packs().unwrap();
        assert!(!library.has_legacy_packs());
        assert!(!only.exists());
        assert_eq!(saved_images(&library), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_old_packs_leaves_a_running_saves_staging_alone() {
        let (dir, library) = library("legacy-staging");
        // An earlier version's save, before it is moved in (REM-008).
        old_layout_save(&dir, &library, 1);
        let before = saved_images(&library);
        old_pack_beside(&dir, &before[0].0);
        let staging = dir.join("staging");
        let saving: Vec<_> = wiki_store::saved_articles::SAVE_STAGING_PREFIXES
            .iter()
            .map(|prefix| staging.join(format!("{prefix}1-2-enwiki.9")))
            .collect();
        let old = [staging.join("install-1-old"), staging.join("remove-2-old")];
        for path in saving.iter().chain(&old) {
            std::fs::create_dir_all(path).unwrap();
        }
        std::fs::write(staging.join(".wpack-spool-3"), b"old").unwrap();
        library.remove_legacy_packs().unwrap();
        for path in &saving {
            assert!(path.exists(), "{path:?}");
        }
        for path in &old {
            assert!(!path.exists(), "{path:?}");
        }
        assert!(!staging.join(".wpack-spool-3").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_while_old_packs_are_removed_keeps_its_images() {
        let (dir, library) = library("legacy-race");
        // An earlier version's save, before it is moved in (REM-008).
        old_layout_save(&dir, &library, 1);
        let before = saved_images(&library);
        // The old pack keeps the shared image on disk once the save is gone.
        old_pack_beside(&dir, &before[0].0);
        library.remove_saved_article("enwiki".into(), PAGE).unwrap();
        let saver = {
            let library = library.clone();
            std::thread::spawn(move || {
                library
                    .save_article_offline_with(
                        wikipedia(200),
                        "enwiki".into(),
                        PAGE,
                        Arc::new(Observer::default()),
                    )
                    .unwrap()
                    .unwrap()
            })
        };
        while !saver.is_finished() {
            library.remove_legacy_packs().unwrap();
        }
        saver.join().unwrap();
        library.remove_legacy_packs().unwrap();
        drop(library);
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(saved_images(&library), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cancelled_or_failed_save_keeps_nothing_and_leaves_an_earlier_save() {
        let (dir, library) = library("failures");
        let cancelled = Arc::new(Observer::default());
        cancelled.cancel.store(true, Ordering::SeqCst);
        assert_eq!(
            library.save_article_offline_with(wikipedia(200), "enwiki".into(), PAGE, cancelled),
            Err(LibraryError::Cancelled)
        );
        assert_eq!(
            library.save_article_offline_with(
                wikipedia(503),
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default())
            ),
            Err(LibraryError::Network)
        );
        assert!(library.list_saved_articles().unwrap().is_empty());
        assert_eq!(residue(&dir), 0);

        let first = library
            .save_article_offline_with(
                wikipedia(200),
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default()),
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            library.save_article_offline_with(
                wikipedia(503),
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default())
            ),
            Err(LibraryError::Network)
        );
        assert_eq!(
            library.list_saved_articles().unwrap(),
            vec![first.saved.clone()]
        );
        // Saving again replaces it in place.
        let again = library
            .save_article_offline_with(
                wikipedia(200),
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default()),
            )
            .unwrap()
            .unwrap();
        assert_eq!(again.replaced_revision, Some(1383416967));
        // The same revision's images were already stored: none twice.
        assert!(again.shared_image_bytes > 0);
        assert_eq!(
            again.saved.total_bytes, first.saved.total_bytes,
            "same revision, same measured size"
        );
        assert_eq!(residue(&dir), 0);
        assert_eq!(
            library.save_article_offline_with(
                wikipedia(200),
                "bad project".into(),
                PAGE,
                Arc::new(Observer::default())
            ),
            Err(LibraryError::InvalidInput)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An interactive map at 35.68 N, 139.41 E, as Wikipedia renders one.
    const TOKYO_MAP: &str = "<figure typeof=\"mw:File/Frame\"><a class=\"mw-kartographer-map mw-kartographer-container\" data-mw-kartographer=\"mapframe\" data-zoom=\"8\" data-lat=\"35.68\" data-lon=\"139.41\" href=\"/wiki/Special:Map/8/35.68/139.41/en\"><img class=\"mw-file-element\" src=\"https://maps.wikimedia.org/img/osm-intl,8,35.68,139.41,300x200.png\" width=\"300\" height=\"200\"></a><figcaption>Map of Tokyo</figcaption></figure>";

    /// The recorded Hypotenuse rendering with `maps` added before its first
    /// figure.
    fn parse_with_maps(maps: &str) -> String {
        let escaped = serde_json::to_string(maps).unwrap();
        let parse = PARSE.replacen(
            "<figure ",
            &format!("{}<figure ", &escaped[1..escaped.len() - 1]),
            1,
        );
        assert_ne!(parse, PARSE);
        parse
    }

    /// The map the pack builder drew: a clean SVG with its own credits.
    fn drawn_map() -> (MediaAsset, Vec<u8>) {
        let svg = wiki_store::pack_svg::sanitize_svg(
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"300\" height=\"200\" \
              viewBox=\"0 0 300 200\"><rect width=\"300\" height=\"200\" fill=\"#dde\"/></svg>",
        )
        .unwrap();
        let asset = MediaAsset {
            source_url: "https://www.openstreetmap.org/?mlat=35.68000&mlon=139.41000#map=8/35.68000/139.41000".into(),
            mime_type: "image/svg+xml".into(),
            sha256: Some(sha_hex(&svg)),
            license: MAP_LICENSE_OSM.into(),
            creator: MAP_CREATOR_OSM.into(),
            attribution: format!("{MAP_CREATOR_OSM}. {MAP_LICENSE_OSM}"),
            is_av_preview: false,
            derivation: Some(MediaDerivation::RenderedMap),
        };
        (asset, svg)
    }

    fn sha_hex(bytes: &[u8]) -> String {
        format!("{:x}", sha2::Sha256::digest(bytes))
    }

    /// Install a pack of Hypotenuse as Wikipedia rendered it (`parse`),
    /// with the builder's drawn map, its images in a volume. `revision`
    /// replaces the pack copy's revision ID. Returns the pack digests.
    fn install_map_pack(
        dir: &Path,
        library: &OfflineLibrary,
        parse: &str,
        revision: Option<u64>,
    ) -> Vec<String> {
        // The builder's article: what a save renders, plus the drawn map.
        let (_, scratch) = self::library("map-pack-build");
        scratch
            .save_article_offline_with(
                wikipedia_serving(200, parse.to_owned()),
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default()),
            )
            .unwrap()
            .unwrap();
        let key = ArticleKey {
            project: "enwiki".into(),
            page_id: PAGE,
        };
        let mut article = scratch.library.open_saved_article(&key).unwrap().unwrap();
        let mut images: Vec<(String, Vec<u8>)> = article
            .media
            .iter()
            .map(|asset| {
                let found = scratch
                    .read_image(asset.sha256.clone().unwrap())
                    .unwrap()
                    .unwrap();
                (found.mime, found.bytes)
            })
            .collect();
        let (map, svg) = drawn_map();
        images.push((map.mime_type.clone(), svg));
        images.sort();
        images.dedup();
        if let Some(revision) = revision {
            article.revision.revision_id = revision;
        }
        attach_maps(&mut article, vec![map]).unwrap();
        let label = |pack_id: &str, lineage: &str| PackLabel {
            pack_id: pack_id.into(),
            project: "enwiki".into(),
            snapshot: "20261101".into(),
            origin: Origin::Custom {
                definition_id: "maps".into(),
            },
            lineage: lineage.into(),
            version: 1,
            source: SourceSnapshot {
                kind: SourceKind::PublicDump,
                snapshot_id: "enwiki-20261101".into(),
                manifest_sha256: "0".repeat(64),
            },
            definition_sha256: "0".repeat(64),
            text_spdx: "CC-BY-SA-3.0".into(),
        };
        let volume = image_volume(&label("maps-images", "enwiki/images/maps"), images).unwrap();
        let pack = article_pack(
            &label("maps", "enwiki/maps"),
            vec![(article, vec![])],
            vec!["enwiki/images/maps".into()],
        )
        .unwrap();
        [("volume", volume), ("pack", pack)]
            .into_iter()
            .map(|(name, built)| {
                let path = dir.join(format!("{name}.wpack"));
                std::fs::write(&path, built.bytes(None).unwrap()).unwrap();
                library
                    .library
                    .install(std::fs::File::open(&path).unwrap(), u64::MAX, |_| true)
                    .unwrap()
                    .digest
            })
            .collect()
    }

    fn save(library: &OfflineLibrary, parse: &str) -> SaveOutcome {
        library
            .save_article_offline_with(
                wikipedia_serving(200, parse.to_owned()),
                "enwiki".into(),
                PAGE,
                Arc::new(Observer::default()),
            )
            .unwrap()
            .unwrap()
    }

    fn remove_packs(library: &OfflineLibrary, digests: Vec<String>) {
        for digest in digests.into_iter().rev() {
            library.remove_pack(digest).unwrap();
        }
    }

    /// The saved page shows the drawn map from its own store, credited.
    fn assert_keeps_the_map(library: &OfflineLibrary) {
        let (map, svg) = drawn_map();
        let digest = map.sha256.unwrap();
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        let shown = format!("src=\"https://foundation.invalid/media/{digest}\"");
        assert!(page.html.contains(&shown), "no drawn map in the saved page");
        assert!(!page.html.contains("Map (online only)"));
        assert!(page.attribution_html.contains("OpenStreetMap contributors"));
        assert!(page.attribution_html.contains("ODbL"));
        let image = library.read_image(digest).unwrap().unwrap();
        assert_eq!(image.mime, "image/svg+xml");
        assert_eq!(image.bytes, svg);
    }

    fn assert_has_no_map(library: &OfflineLibrary) {
        let digest = drawn_map().0.sha256.unwrap();
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert!(page.html.contains("Map (online only)"));
        assert!(!page.html.contains(&digest));
        assert_eq!(library.read_image(digest).unwrap(), None);
    }

    /// REM-014.3, owner decision 18a: a pack article's drawn map is kept by
    /// the saved copy, so it shows after the pack is removed. A later
    /// update, with the pack gone, keeps it too.
    #[test]
    fn a_saved_pack_article_keeps_its_drawn_map_after_the_pack_is_removed() {
        let (dir, library) = library("drawn-map");
        let parse = parse_with_maps(TOKYO_MAP);
        let packs = install_map_pack(&dir, &library, &parse, None);
        let first = save(&library, &parse);
        remove_packs(&library, packs);
        assert_keeps_the_map(&library);

        let again = save(&library, &parse);
        assert_eq!(again.saved.images, first.saved.images);
        assert_keeps_the_map(&library);
        assert!(library.remove_saved_article("enwiki".into(), PAGE).unwrap());
        assert_eq!(
            library.read_image(drawn_map().0.sha256.unwrap()).unwrap(),
            None
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The path the apps offer for a page a pack holds: a copy saved
    /// before the pack was installed (no map) is updated.
    #[test]
    fn updating_an_older_save_takes_the_installed_packs_drawn_map() {
        let (dir, library) = library("drawn-map-update");
        let parse = parse_with_maps(TOKYO_MAP);
        save(&library, &parse);
        assert_has_no_map(&library);
        let packs = install_map_pack(&dir, &library, &parse, None);
        assert_eq!(
            status(&library, false).availability,
            OfflineAvailability::PackOwned
        );
        save(&library, &parse);
        remove_packs(&library, packs);
        assert_keeps_the_map(&library);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The pack is often of an older revision than the one saved: the map
    /// is kept where the saved text still has the same map.
    #[test]
    fn a_newer_revision_keeps_the_drawn_map_only_for_the_same_map() {
        for (moved, label) in [(false, "drawn-map-newer"), (true, "drawn-map-moved")] {
            let (dir, library) = library(label);
            let parse = parse_with_maps(TOKYO_MAP);
            let packs = install_map_pack(&dir, &library, &parse, Some(1_000_000));
            let now = if moved {
                parse_with_maps(&TOKYO_MAP.replace("35.68", "34.69"))
            } else {
                parse
            };
            save(&library, &now);
            remove_packs(&library, packs);
            if moved {
                assert_has_no_map(&library);
            } else {
                assert_keeps_the_map(&library);
            }
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Owner decision 18b: the save from a pack. No connector exists here, so
    /// no request can be made.
    fn save_from_pack(library: &OfflineLibrary) -> SaveOutcome {
        library
            .save_pack_article_offline("enwiki".into(), PAGE)
            .unwrap()
            .expect("a pack holds the page")
    }

    /// Files in the library's saved store: the bytes saves hold themselves.
    fn saved_files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir.join("library").join("saved-objects"))
            .unwrap()
            .flat_map(|prefix| std::fs::read_dir(prefix.unwrap().path()).unwrap())
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Everything a reader sees of the page: its reader document, display
    /// page, credits and every image's bytes.
    fn read_whole(library: &OfflineLibrary) -> (String, ArticlePageView, Vec<(String, Vec<u8>)>) {
        let reader = library
            .open_reader_page("enwiki".into(), PAGE, false)
            .unwrap()
            .unwrap();
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        let mut images: Vec<(String, Vec<u8>)> = page
            .images
            .values()
            .map(|sha| {
                let found = library.read_image(sha.clone()).unwrap().unwrap();
                (sha.clone(), found.bytes)
            })
            .collect();
        images.sort();
        images.dedup();
        (
            reader.document,
            (
                page.html,
                page.attribution_html,
                page.revision_id,
                page.title,
            ),
            images,
        )
    }

    type ArticlePageView = (String, String, u64, String);

    #[test]
    fn a_pack_article_saves_with_no_connection_and_reads_the_same_after_the_pack_is_removed() {
        let (dir, library) = library("pack-save");
        let parse = parse_with_maps(TOKYO_MAP);
        assert_eq!(
            library.save_pack_article_offline("enwiki".into(), PAGE),
            Ok(None),
            "no pack holds the page yet"
        );
        let packs = install_map_pack(&dir, &library, &parse, None);
        let installed = read_whole(&library);
        assert!(installed.2.len() >= 4, "figures and the drawn map");

        let outcome = save_from_pack(&library);
        assert_eq!(outcome.saved.revision_id, 1383416967);
        assert_eq!(outcome.saved.images, installed.2.len() as u64);
        let image_bytes: u64 = installed.2.iter().map(|(_, b)| b.len() as u64).sum();
        assert!(outcome.saved.total_bytes > image_bytes);
        assert_eq!(outcome.shared_image_bytes, 0);
        assert_eq!(outcome.downloaded_bytes, 0);
        assert_eq!(outcome.missing_images, 0);
        assert_eq!(outcome.replaced_revision, None);
        // The save copied every image: it owns its bytes (decision 18c).
        assert_eq!(saved_files(&dir).len(), 1 + installed.2.len());
        assert_eq!(status(&library, false).saved, Some(outcome.saved.clone()));
        // Saving again changes nothing on disk.
        let files = saved_files(&dir);
        assert_eq!(save_from_pack(&library).replaced_revision, Some(1383416967));
        assert_eq!(saved_files(&dir), files);

        remove_packs(&library, packs);
        assert_eq!(saved_files(&dir).len(), 1 + installed.2.len());
        drop(library);
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(
            status(&library, false).availability,
            OfflineAvailability::Saved
        );
        assert_eq!(read_whole(&library), installed);
        assert!(
            installed.1 .1.contains("CC BY-SA 3.0"),
            "the pack's licence"
        );
        assert_keeps_the_map(&library);

        assert!(library.remove_saved_article("enwiki".into(), PAGE).unwrap());
        assert!(saved_files(&dir).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Removing the save while its pack is installed frees only what the
    /// save alone holds; the pack reads as before.
    #[test]
    fn removing_a_save_of_an_installed_pack_article_leaves_the_pack_whole() {
        let (dir, library) = library("pack-save-remove");
        let parse = parse_with_maps(TOKYO_MAP);
        install_map_pack(&dir, &library, &parse, None);
        let installed = read_whole(&library);
        save_from_pack(&library);
        assert!(library.remove_saved_article("enwiki".into(), PAGE).unwrap());
        assert!(saved_files(&dir).is_empty());
        assert_eq!(read_whole(&library), installed);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The image volume is not installed: the text is saved, the missing
    /// images are counted and noted as the reader notes them, and saving
    /// again once the volume has arrived keeps them.
    #[test]
    fn a_pack_article_saves_without_its_missing_image_volume() {
        let (dir, library) = library("pack-save-no-volume");
        let parse = parse_with_maps(TOKYO_MAP);
        let (other_dir, other) = self::library("pack-save-no-volume-build");
        install_map_pack(&other_dir, &other, &parse, None);
        let install = |name: &str| {
            library
                .library
                .install(
                    std::fs::File::open(other_dir.join(name)).unwrap(),
                    u64::MAX,
                    |_| true,
                )
                .unwrap()
                .digest
        };
        let pack = install("pack.wpack");

        let outcome = save_from_pack(&library);
        assert_eq!(outcome.missing_images, outcome.saved.images);
        assert!(outcome.missing_images >= 4);
        assert_eq!(saved_files(&dir).len(), 1);
        library.remove_pack(pack).unwrap();
        let note = "Image not installed";
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert!(page.html.contains(note), "{}", page.html);
        assert_eq!(page.unavailable_images.len() as u64, outcome.saved.images);
        let reader = library
            .open_reader_page("enwiki".into(), PAGE, false)
            .unwrap()
            .unwrap();
        assert!(reader.document.contains(note));

        // The volume and pack arrive, the article is saved again, and both go.
        let volume = install("volume.wpack");
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert!(!page.html.contains(note));
        let pack = install("pack.wpack");
        assert!(status(&library, false).pack_adds_images);
        assert_eq!(save_from_pack(&library).missing_images, 0);
        assert!(!status(&library, false).pack_adds_images);
        library.remove_pack(pack).unwrap();
        library.remove_pack(volume).unwrap();
        assert_keeps_the_map(&library);
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert!(page.unavailable_images.is_empty(), "{page:?}");
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(other_dir);
    }

    /// The existing update rule: the newest save replaces the saved copy,
    /// and says which revision it replaced.
    #[test]
    fn saving_from_a_pack_replaces_a_saved_copy_of_another_revision() {
        let (dir, library) = library("pack-save-replace");
        let parse = parse_with_maps(TOKYO_MAP);
        save(&library, &parse);
        let packs = install_map_pack(&dir, &library, &parse, Some(1_000_000));
        let outcome = save_from_pack(&library);
        assert_eq!(outcome.saved.revision_id, 1_000_000);
        assert_eq!(outcome.replaced_revision, Some(1383416967));
        remove_packs(&library, packs);
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert_eq!(page.revision_id, 1_000_000);
        assert_keeps_the_map(&library);
        // An online save over it is Wikipedia's text under its licence.
        save(&library, &parse);
        let page = library.open_page("enwiki".into(), PAGE).unwrap().unwrap();
        assert!(page.attribution_html.contains("CC BY-SA 4.0"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
