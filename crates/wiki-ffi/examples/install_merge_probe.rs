//! REM-017.3: what one more install costs on a merged library.
//!
//! `cargo run --release -p wiki-ffi --example install_merge_probe -- <library-dir> <pack-id> <copy-of-that-pack.wpack>`
//!
//! Removes the installed pack `<pack-id>`, merges, installs the file again
//! (it is moved into the library: pass a copy), then merges, timing each.
//! It writes to the library. Prints one JSON object.

use std::sync::Arc;
use std::time::Instant;

use wiki_ffi::android::{DownloadObserver, InstallReviewer, OfflineLibrary, PackReview};

struct Never;
impl DownloadObserver for Never {
    fn progress(&self, _: u64, _: u64) {}
    fn is_cancelled(&self) -> bool {
        false
    }
}
struct Yes;
impl InstallReviewer for Yes {
    fn approve(&self, _: PackReview) -> bool {
        true
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, pack_id, file] = args.as_slice() else {
        return Err("usage: install_merge_probe <library-dir> <pack-id> <pack-copy>".into());
    };
    let e = |e: wiki_ffi::android::LibraryError| format!("{e:?}");
    let library = OfflineLibrary::new(dir.clone()).map_err(e)?;
    let digest = library
        .list_packs()
        .map_err(e)?
        .into_iter()
        .find(|p| &p.pack_id == pack_id)
        .ok_or("pack not installed")?
        .digest;
    let mut out = Vec::new();
    let mut time = |name: &str, run: &mut dyn FnMut() -> String| {
        let started = Instant::now();
        let note = run();
        out.push(format!(
            "\"{name}\":{{\"s\":{:.2},\"note\":\"{note}\"}}",
            started.elapsed().as_secs_f64()
        ));
    };
    let merge = |library: &Arc<OfflineLibrary>| {
        let r = library.merge_search_index(Arc::new(Never)).unwrap();
        format!(
            "segments {} -> {}, {} steps",
            r.segments_before, r.segments_after, r.steps
        )
    };
    time("remove", &mut || {
        library.remove_pack(digest.clone()).unwrap();
        String::new()
    });
    time("merge_after_remove", &mut || merge(&library));
    time("install", &mut || {
        library
            .install_pack_file(file.clone(), Arc::new(Yes), 1 << 33)
            .unwrap();
        String::new()
    });
    time("merge_after_install", &mut || merge(&library));
    println!("{{{}}}", out.join(","));
    Ok(())
}
