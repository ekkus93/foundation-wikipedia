# REM-022.1: search results on the A54 before the ranking fix (2026-12-24)

The ranking defect of [R-022](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-022) **reproduces in the installed app**. For all six queries the article named by the query is not among the results.

This is the "before" record only. It is not the committed regression that REM-022.1 also asks for.

## App and library

- Device: the owner's Galaxy A54, release app `org.foundationlibrary.reader`.
- `versionName=0.1.0`, `versionCode=1`, `lastUpdateTime=2026-12-22 06:54:39`, so it was installed before the title ordering fix `4005ece4` (2026-12-24).
- Library: 20 of 49 packs at version 2, the rest at version 1. The pack import is paused and was not resumed. The app's Offline packs screen read "Installed 20 packs. Stopped; 29 packs were not tried."

## Results

First 10 titles, in the order shown. The app asks for 20 results, and all 20 were read for each query (the first screen and two scrolls).

| # | DNA | Water | Gravity |
| --- | --- | --- | --- |
| 1 | DNA photolyase | Sustainable Dairying: Water Accord | Emergent gravity |
| 2 | Site-specific DNA-methyltransferase | Lower Woodford Water Meadows | Gravity (software) |
| 3 | Alkylated-DNA glycohydrolase (releasing methyladenine and methylguanine) | Surface Water Improvement and Management Program | Composite gravity |
| 4 | Terminally redundant DNA | Ministry of Water Resources | Gravity-assisted microdissection |
| 5 | DNA analyzer | Global Water Policy Project | Submerged specific gravity |
| 6 | Vent DNA polymerase | Hot water extraction | Bi-scalar tensor vector gravity |
| 7 | DNA Repair (journal) | Ministry of Water and Environment (Yemen) | List of loop quantum gravity researchers |
| 8 | DNA Research | End Water Poverty | Pacific Coast Gravity Meeting |
| 9 | DNA polymerase (disambiguation) | Foundation Cearense for Meteorology and Water Management | Gravity feed |
| 10 | DNA/RNA non-specific endonuclease | Ministry of Water Resources and Environment | Strong gravity |
| Named article | "DNA": not shown | "Water": not shown | "Gravity": not shown |
| Search time (approximate) | 0.43 s; 0.03 s when repeated | 0.62 s | 0.21 s |

| # | Evolution | Cell | Electron |
| --- | --- | --- | --- |
| 1 | Evolution: The Story of Life | Granule-cell–Purkinje-cell synapse | Electron transfer complex I |
| 2 | Biological Evolution: Facts and Theories | Chief cell | Non-bonding electron |
| 3 | Molecular Phylogenetics and Evolution | Oxyphil cell (pathology) | Bonding electron |
| 4 | Bacterial evolution | Stodtmeister cell | Electron magnetic resonance |
| 5 | The Causes of Evolution | Induced thymic epithelial cell | Fluctuation electron microscopy |
| 6 | Creation by Evolution | Periglomerular cell | Relativistic electron beam |
| 7 | Journal of Mammalian Evolution | Plant Cell Reports | IEEE Electron Device Letters |
| 8 | Evolution & Development | Mucin 21, cell surface associated | Phenom (electron microscope) |
| 9 | Gas evolution reaction | Stem cell chip | German Society for Electron Microscopy |
| 10 | Brain, Behavior and Evolution | T cell receptor alpha joining 56 | Electron interferometer |
| Named article | "Evolution": not shown | "Cell (biology)": not shown | "Electron": not shown |
| Search time (approximate) | 0.31 s | 0.82 s | 0.21 s |

## Timings

The times are the app's own log line (`FoundationLibrary: Offline search found N in X ms`). Treat them as approximate: one run each (two for DNA), with the cache state not controlled. They are not the cold and warm measurements of REM-022.3.

## How it was done

- Over `adb`, using only taps, typing, scrolling, the UI dump, screenshots and the app's own log line.
- The search source was set to "Wikipedia" when the app was opened. It was changed to "Packs" for these searches, so every result above is from the offline library, and set back to "Wikipedia" afterwards. "Work offline" was off and was not changed.
- Each query was typed into an empty search field and submitted with Enter.
- On the first DNA attempt the keyboard was still open, and the scroll swipes typed stray text into the field. The results did not change. The keyboard was closed and DNA was searched again, which is why DNA has two times.
- No article was opened. Nothing was imported, removed, downloaded or installed.
- Screenshots are kept locally in `tmp/rem-022-1-a54-before/` and are not committed: the status bar shows the phone's notification icons.
