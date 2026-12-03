# UPD-003 — rebuilding a custom pack from a newer dump (2026-12-03)

Code: `83abd8ee`.

Before this, a pack definition pinned one dump generation, and moving it to a newer one meant editing the definition by hand.

## Rebasing a definition onto a newer dump

`Workspace::rebase_definition` (and `PackDefinition::rebased`) pins a saved definition to a newer generation of the same project.

- **Your selection is kept:** name, titles in and out, category roots, depth, limits, page IDs and categories left out are unchanged. Only the source pin and, for a category definition, the five tables' digests change.
- **A new pack name:** the pack is renamed for the new generation (`noble-gases` or `noble-gases-20261001` built from 2026-11-01 becomes `noble-gases-20261101`). The rebuild is therefore a new pack that installs beside the earlier one, which is kept.
- **Source provenance is checked:**
  - The generation's checksum list (`SHA256SUMS`) must match a SHA-256 the user obtained independently, as for the original definition. It must be for this project and generation, in the current-content dump's format (`parse_pinned_inventory`).
  - The member is one that list declares; `--member` names it when the generation has several.
  - The generation must be newer than the one pinned.
  - The member is imported later against its pinned digest, before a build can start. A category definition's new tables are hashed, pinned and imported from the folder the user gives.
  - Anything refused changes nothing.
- **The earlier definition:** it is replaced in the workspace. Earlier jobs keep their own copy, and their packs stay listed.

## Comparing a rebuild with the earlier pack

`rebuild_compare::compare_packs` (used through `Workspace::compare_jobs`) verifies and unpacks both packs as an installer would, into a private scratch folder it removes afterwards. Articles are matched by page ID, so a renamed page is the same article, and compared by revision. Images are compared by the SHA-256 of their bytes. The comparison lists revised, added and removed articles and counts the unchanged ones; images are counted as added, removed and kept. `Workspace::previous_build` finds the latest earlier build of the same definition from an older dump.

## Where it is offered

- **CLI:**
  - `wiki-pack workspace <root> rebase <definition-id> <generation> <SHA256SUMS-sha256> (--inventory <file> | --fetch) [--member <name>] [--tables <dir>]`. `--fetch` downloads the list from dumps.wikimedia.org over certificate-verified HTTPS.
  - `wiki-pack workspace <root> compare [--json] <old-job> <new-job>`.
- **Desktop (Pack Builder › My packs):** a finished build offers:
  - "Rebuild from a newer dump…": dump date and the checksum list's SHA-256. The app fetches the list over verified HTTPS and asks for the tables folder for a category definition, then says what to import and that the earlier pack is kept.
  - "Compare with the earlier build".
  - After rebasing, the existing Import and Build again buttons finish the rebuild.

## A real rebuild: Noble gases, simplewiki 2026-10-01 → 2026-11-01

These steps ran in a fresh workspace (`tmp/upd003`, not committed), with the release CLI.

1. **The October build.** The Noble gases definition (from PUI-002) was pinned to the 2026-10-01 dump: member `simplewiki-2026-10-01-p1p1284926.xml.bz2`, SHA-256 `581e9690…`, from the published `SHA256SUMS`, plus its five tables.
   - Its categories selected 10 articles. The first build stopped at "Unseptbium": the API refused to render that revision because the page was deleted from Simple English Wikipedia on 2026-11-03 (deletion log). That is a real limit of building from an older dump.
   - With "Unseptbium" left out (a user choice in the definition), the build made `simplewiki-noble-gases`: 9 articles from 2026-10-01, 19 images, 2.1 MB.
2. **Rebase.** `rebase simplewiki-noble-gases 2026-11-01 <digest> --fetch --tables <November tables>`:
   - A wrong digest was refused (`DigestMismatch`), and nothing changed.
   - The right digest, `1023faa9…`, matches the one pinned independently during PUI-002. The definition then used `simplewiki-2026-11-01-p1p1289025.xml.bz2` (`4176326b…`) and builds as `simplewiki-noble-gases-20261101`.
   - The exclusion of "Unseptbium", the category root, the depth (0) and the page limit (20) were kept. The pinned tables equal the PUI-002 pins.
3. **The November build.** The member was imported, SHA-256 checked. The build made `simplewiki-noble-gases-20261101`: 9 articles from 2026-11-01, 19 images, 2.1 MB.
4. **The comparison.** `compare` reported: `20261001 → 20261101: 1 articles revised, 0 added, 0 removed, 8 unchanged; 0 images added, 0 removed, 19 kept`. The revised article was Oganesson (revision 10974851 → 11033013).

Two bugs found by this run were fixed before the commit:
- `rebase --fetch` swallowed the option after it.
- `compare` failed on a relative workspace path: staging checks every ancestor of its folder, and a relative path's last ancestor is the empty path. The scratch folder is now made absolute. The workspace test opens the workspace by a relative path, and it fails without the fix.

## Android: imported as custom, beside the earlier pack

On the owner's Galaxy A54 both exported packs were imported through Settings › Wikipedia & Offline Data › Import a .wpack file and the system file picker.

- **Review dialog:** each showed "Install custom pack?" with the trust status "Custom — integrity verified", the pack ID, 9 articles, 2.0 MB and "19 images, each credited with its creator and licence".
- **Installed:** both installed side by side on the phone's card (`simplewiki-noble-gases` and `simplewiki-noble-gases-20261101`).
- **Installed records:** each reads trust "Custom — integrity verified", origin `custom` (definition `simplewiki-noble-gases`), snapshots `20261001` and `20261101`.
- **Not updates:** official updates (UPD-002) are offered only for Verified publisher packs, so a custom rebuild is never offered or labelled as an official update.

## Tests

- `a_definition_is_rebuilt_from_a_newer_dump_and_compared_with_its_earlier_pack` (`wiki-pack-builder`): the whole path through the workspace.
  - Refused: a wrong digest, a list for another generation, an undeclared member and an older generation, each leaving the definition unchanged.
  - Kept: the selection. The new member's import is checked against its digest, and a tampered copy is refused.
  - The rebuild gets its new name and snapshot, and the earlier build is found and compared.
  - Comparison through a relative workspace path; no scratch left behind.
  - Both packs exported and installed side by side as custom, neither claiming official origin.
- `a_rebased_definition_keeps_every_choice_and_names_the_new_pack`, `rebuilt_pack_ids_carry_the_new_generation` (`pack_build`).
- `articles_are_matched_by_page_id_and_compared_by_revision` (`rebuild_compare`): revised, renamed, added, removed and image counts.
- `the_workspace_cli_rebases_a_definition_onto_a_newer_dump` (`wiki-pack`): the CLI refuses as the workspace does (wrong digest, missing or doubled list source, unknown option) and keeps the selection.
- Desktop frontend: `a rebuild compares articles and images with the earlier pack (UPD-003)`.

**Totals:** 1,487 Rust workspace tests pass; clippy and formatting are clean; the desktop's 68 Rust and 157 frontend tests pass; fixture provenance is verified.

## CI

`83abd8ee`: [Rust workspace 47176567073](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47176567073), [Platform shells 47176566939](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47176566939), [Android FFI bridge 47176567272](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47176567272), [Desktop Windows and macOS 47176567071](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47176567071), [Desktop launch smoke 47176567105](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47176567105) passed.

## Not yet

- **The desktop rebuild buttons were not clicked in the running app.** The path they call is the one the CLI ran for real (the same `Workspace` calls), and the frontend is covered by its tests. The tables folder for a category definition comes from the system folder dialog, which is still unexercised under automation (PUI-002).
- **Rebuilding from an older dump** can meet pages deleted since. The build stops at the first one and names it; the user can leave it out.
