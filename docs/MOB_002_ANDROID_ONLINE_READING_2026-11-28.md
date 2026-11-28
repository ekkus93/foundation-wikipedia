# MOB-002 — reading Wikipedia online on Android (2026-11-28)

Code: `66369101`. The spec says the Android app "can search, read online and offline". Until now Android read only from packs.

## What was built

- **Transport (`wiki_ffi::online_https`).** Android has no curl, so the Wikipedia Action API now also runs over the existing rustls client, with the operating system's certificate verifier. It accepts exactly the requests the desktop's curl transport accepts: canonical read-only Action API URLs on `<language>.wikipedia.org`, checked by the shared `WikipediaRequests::accepts_transport_url`. It never follows a redirect: only a 200 is read. Responses are capped, and may be sized, chunked or delimited by the connection closing. A compressed body, or one framed both by length and by chunks, is refused. Every request sends `User-Agent: FoundationLibrary/0.1 (+https://github.com/ekkus93/foundation-wikipedia)`; the pack downloader now sends the same.
- **FFI (`WikipediaOnline`).** `search`, `open_page` (by stable page ID) and `open_title` (following a redirect). A missing page is `None`. The search, the revision pinning and the redirect checks are the shared `wiki_source` code the desktop uses.
- **Document (`reader_document::online_reader_document`).**
  - The HTML is sanitised again with the desktop's online sanitiser, so image sources come only from Wikimedia's media and math hosts.
  - The page's Content-Security-Policy repeats that limit.
  - The page is labelled "Revision N · live from Wikipedia, not saved" and credits the revision's authors under CC BY-SA 4.0, with a link to the page history.
- **Android reader.**
  - **Search source.** A "Wikipedia" / "Offline pack" choice sits above the search box. Without a choice it uses the pack when one is active (offline first), and Wikipedia otherwise. With Work offline on, the Wikipedia choice reads "Wikipedia (Work offline is on)" and is disabled.
  - **History.** Each history entry records its source and keeps it through saved state.
  - **Links.** Links on a live page open the live article they name.
  - **Images.** While a live page is shown, the WebView may load only from Wikimedia's image hosts (`ReaderLinks.onlineImageAllowed`). Everything else is refused, and so is every image while Work offline is on.
  - **Going offline.** Turning Work offline on keeps the open page's text and stops its images. Going back to a live page while offline says "Reading Wikipedia online needs Work offline to be off." and requests nothing.

## Tests

- **Rust (`online_https`):**
  - Search over a local TLS server returns hits whether the response is sized, chunked (with chunk extensions and a trailer) or delimited by close. The request is checked for the host, the exact path prefix, `Accept`, `Accept-Encoding: identity` and the User-Agent.
  - These are refused: a redirect, both framings at once, gzip, a bad or short chunk, two transfer encodings, a 503, and a body over the cap.
  - Non-canonical URLs (another host, a look-alike host, http, `action=edit`, an extra parameter, a `/wiki/` page) are refused without any connection.
  - Bad input is refused before any request.
- **Rust live (opt-in, `FOUNDATION_LIVE_WIKIPEDIA=1 … --ignored`):** passed on this machine.
  - Search found "Moon", and *Moon* opened at revision 1388389273 as a 1.1 MB document with images from `upload.wikimedia.org` and no script.
  - Opening it by page ID gave the same revision, and a missing title gave `None`.
- **Kotlin unit tests:**
  - Live and pack entries for the same page stay distinct through save and restore, and a malformed source is refused.
  - `onlineImageAllowed` accepts the media and formula hosts and refuses the rest: http, look-alike hosts, a port, the API, the maps server, unusual characters and main-frame loads.
- **Instrumented `OnlineReaderUiTest`:**
  - `workOfflineKeepsSearchOnThePack` runs in CI too.
  - `searchAndReadLiveWikipedia` is opt-in (`-e onlineLive true`) and passed on the Samsung Galaxy A54:
    - It searched Wikipedia, opened *Moon*, and found network loads allowed for the live page.
    - An `upload.wikimedia.org` image was let through, while another host, the API and the maps server were refused.
    - Following a link opened *Earth*.
    - With Work offline on, the image was refused, network loads were blocked, and Back gave the "needs Work offline to be off" message.
- **By hand on the A54** (driven over adb): the real app searched Wikipedia for "Moon" and opened it in dark theme. The photograph, the infobox table and the symbol images all showed.
- **Full suite:** `OK (51 tests)` on the A54 and in CI.

## Not covered

- **Language.** Only English Wikipedia (`enwiki`) is searched online; the desktop lets the reader choose a language.
- **Bookmarks, history and chat.** Live pages cannot be bookmarked, are not recorded in history and cannot be used for article chat, which works only on pack articles.
- **Images.** Images on live pages do not open full screen.
- **Caching.** There is no temporary cache of live pages on Android; the desktop's is in memory.
- **Network log.** No per-app network measurement was taken for online reading; the requests are limited by the code and tests above.

## CI

On `66369101` all five workflows passed:
- [Rust workspace 46164370331](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46164370331)
- [Android FFI bridge 46164370285](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46164370285) (`OK (51 tests)`)
- [Android install smoke 46164370276](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46164370276)
- [Android Rust ABI qualification 46164370314](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46164370314)
- [Platform shells 46164370263](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46164370263)
