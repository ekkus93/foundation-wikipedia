# REM-009.3 on the A54: interrupted folder imports (2026-12-20)

**Goal (REM-009.3):** after a WorkManager, process or system interruption, a folder import either recovers or reports itself unfinished; an unavailable folder or card cannot quietly complete an import it still owes.

**Setup**
- **Phone:** the owner's Samsung Galaxy A54 (`R5CW31AX4FL`), Android 17.
- **Build:** the side-by-side `.remtest` debug build from `fdb24363`, with its own library on internal storage. The real app and library were not touched.
- **Packs:** copied into `Download/` test folders: `enwiki-cs-01` with its image volumes, and `enwiki-images-maths-01` (about 1 GB, so an import lasts long enough to interrupt).

## What was checked

| Interruption | Result |
| --- | --- |
| Force-stop during "Installing 1 of 1" of the 1 GB volume | Nothing half-installed appeared: the library listed only packs whose install had finished, and the article packs listed the missing volumes by name. On reopening the app, WorkManager resumed the owed import, which finished. |
| Import the same folder again | "No packs were installed. 2 were already installed." Re-importing does not duplicate or replace anything. |
| Delete the source file during the copy | The import still finished, because the app already held the file open and Android keeps an open file readable. **This is not a lost-access test.** |

## Observations
- `enwiki-cs-01` lists many missing image volumes by name (maths 01–04, physics 01–03, …). That's correct, but long; a summary line could replace it. This is a follow-up, not a defect.
- WebView "ANR Variations" files in the app's folder are WebView's own variation seeds, not app ANRs.

## Still to do for REM-009.3
- **Real loss of access to the source partway through:** remove or unmount the card that holds the import folder during a copy, and revoke the folder permission. Removing the card needs the owner, so this will run with REM-009.4.
- **A system-initiated stop** (low memory, a WorkManager constraint) rather than a force-stop.
