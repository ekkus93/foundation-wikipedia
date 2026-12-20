# REM-014.4 availability tests: evidence so far (2026-12-20)

Status: **evidence complete.** Exact-head CI on `041ad82f` passed 3/3 (Rust workspace, Android FFI bridge, Platform shells). The owner ticks the parent.

| Part | Evidence | Exact-head CI |
| --- | --- | --- |
| Volumes arriving later | Android `VolumeArrivesLaterUiTest` (`f2f86a14`), desktop `libraryChanges.test.mjs` (`cbc9fc22`). See `REM_014_A54_SCREENS_AND_LATE_VOLUMES_2026-12-20.md`. | f2f86a14 4/4; dadf60a7 4/4 |
| Explicitly omitted assets | Builder tests per category (`public_dump_pack.rs`), `an_accepted_omission_is_listed_with_its_reason_and_never_as_missing` (ffi), `a_saved_article_keeps_its_recorded_omissions` (store), convert_v2 tests. **New:** `b6722f31` marks a left-out figure `foundation-image-omitted`, apart from `foundation-image-unavailable`. The app reader stylesheet (used by Android) had no rule for either note; it now draws a quiet box and a dashed box, matching desktop. Test: `a_left_out_figure_and_an_uninstalled_one_are_told_apart_in_one_article` (failed before the fix). | b6722f31 5/5 |
| Shared-save cleanup | Store: `saves_share_bytes_and_the_last_owner_reclaims_them`, `a_save_owns_its_images_whatever_happens_to_the_packs_holding_them` (both orders), `interrupted_saves_are_reclaimed_like_interrupted_installs`. ffi: the `removing_old_packs_*` set, `a_shared_volume_is_kept_while_any_pack_uses_it`. | existing |
| Network-off resources | Sanitiser and CSP tests (`reader_document.rs`, `ReaderWebViewPolicyTest`, `privacyClaims.test.mjs`). **New:** `a_saved_articles_stored_page_loads_nothing_remote_when_read` (`d1a1da8e`) puts remote images, `srcset`, stylesheets, CSS `url()`, scripts, frames, objects and video into a saved page; the reader document keeps none of them and draws figures only from the library. | d1a1da8e 5/5 |
| A/V local previews | `av_preview.rs` and `reader_document.rs` tests. **New:** `a_packed_video_reads_back_as_its_local_still_with_a_play_online_link` (`e70c9545`): build, install and read. The still comes from the volume and is credited, with "Play online (needs Internet)" notes for video and audio, and no player, stream or remote poster. | e70c9545 5/5 |
| Connected playback policy | Android: `OutsideLinkPolicyTest` (offline and no-network refused; A/V follows the Wi-Fi-only setting). Desktop: one-time stream disclosure (`avStream.test.mjs`, `privacyClaims.test.mjs`). | existing |

## Remaining

1. ~~See the new note styling on the A54~~ **Done 2026-12-20** in the side-by-side `.remtest` build (A54, Android 17), with a one-article demo pack holding one figure left out (too large) and one in an image volume not installed:
   - The left-out figure showed a quiet box, and the uninstalled one a dashed, tinted box, with the repair banner ("1 image in this article is not available offline … Manage image volumes") below. The install review named the volume the images need.
   - **Found on the phone:** a broken-image icon with its alt text sat above the left-out note. Building a pack removed a left-out image's `src` but kept its `<img>` tag. Fixed in `041ad82f`: the build now removes the whole image, and any link that held only it, as the reader already did for uninstalled figures. The reader also drops that empty frame from packs built earlier, so they read correctly without a rebuild. Tests: `a_left_out_figure_leaves_no_empty_frame_or_dead_link` and `a_left_out_figures_empty_frame_from_an_earlier_pack_is_dropped_when_read`, both failing before the fix. After installing the fixed build, the same (pre-fix) demo pack showed both notes with no empty frame.
   - The demo pack was deleted from the phone afterwards; the real app was not touched.
2. ~~Owner decision on desktop A/V~~ **Decided 2026-12-20:** the metered-connection rule is Android only. On desktop the one-time disclosure is the policy, which existing tests cover (`avStream.test.mjs`, `privacyClaims.test.mjs`). See `OWNER_DECISIONS_2026-12-18.md` D-AV.
