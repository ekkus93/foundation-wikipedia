# REM-022.3 (host): install and search on the full science library

Date: 2026-12-24. Requirement: [R-022](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-022).
Covers the host parts of REM-022.1 and REM-022.3, and a full-scale timing of the
[REM-021.3](REM_021_3_INGEST_WRITE_PATH_2026-12-24.md) install path. Nothing was
measured on the phone, and no checklist box is ticked. No library code changed.

## Summary

- All 49 version 2 article packs install into 233,145 articles.
- The [ordering fix](REM_022_2_TITLE_RANKING_2026-12-24.md) holds on real data: of 54 queries with an expected article, 48 put it first (10 before the fix), and all 54 list it in the 20 results (39 did not before).
- **Defect:** titles beginning with the query are picked in alphabetical order, so prominent ones ("Group theory", "Theory of relativity", "Cell division") can be missing from the 20 results.
- Search cost in bytes is about what it was before the fix. It still grows with how often the words occur.

## Setup

- Linux host, NVMe disk, 16 threads, load average 14 to 30 from other builds. Times are approximate; byte and read counts are the better figures.
- Packs: the 49 `enwiki-{maths,physics,cs,biology,chemistry,earthspace}` article packs from the build card (3.48 GB), installed in path order. No image volumes.
- Install: `crates/wiki-store/examples/install_timing.rs <root> none <packs>`, release build.
- Search: `crates/wiki-ffi/examples/search_probe.rs`, which calls `OfflineLibrary::search` as both apps do.

## Install

668.6 s for the 49 packs: 7.5 to 21.7 s each, 13.6 s on average. The time per pack did not clearly grow with the library.

| | After the installs | After the search merge |
|---|---|---|
| Database bytes | 1,321,308,160 | 1,321,545,728 |
| Pages (4 KiB) | 322,585 | 322,643 |
| Free pages | 448 | 10,360 |
| FTS5 segments | 35 | 2 |

The merge (`merge_search_index`, run once after the batch, as Android does) took 41.3 s in 471 steps and settled; a second call did nothing. The library also holds 233,145 titles: these packs carry no redirect titles.

| Pack | Seconds | Segments after | Pack | Seconds | Segments after |
|---|---|---|---|---|---|
| biology-01 | 7.5 | 14 | physics-04 | 11.6 | 32 |
| biology-02 | 7.8 | 16 | earthspace-01 | 21.7 | 19 |
| biology-03 | 10.2 | 3 | earthspace-02 | 12.5 | 28 |
| biology-04 | 16.0 | 21 | earthspace-03 | 12.8 | 31 |
| biology-05 | 15.9 | 23 | earthspace-04 | 15.2 | 13 |
| biology-06 | 18.6 | 16 | earthspace-05 | 10.6 | 27 |
| biology-07 | 18.6 | 17 | earthspace-06 | 10.3 | 27 |
| biology-08 | 14.3 | 17 | earthspace-07 | 18.7 | 13 |
| biology-09 | 14.8 | 7 | earthspace-08 | 14.0 | 25 |
| biology-10 | 7.7 | 20 | earthspace-09 | 18.7 | 28 |
| biology-11 | 17.9 | 25 | earthspace-10 | 21.2 | 29 |
| biology-12 | 19.9 | 16 | earthspace-11 | 20.1 | 32 |
| biology-13 | 8.5 | 19 | earthspace-12 | 17.6 | 29 |
| biology-14 | 16.5 | 8 | earthspace-13 | 21.3 | 28 |
| cs-01 | 9.4 | 17 | earthspace-14 | 14.3 | 32 |
| cs-02 | 9.6 | 17 | earthspace-15 | 16.7 | 39 |
| maths-01 | 11.4 | 29 | earthspace-16 | 17.3 | 25 |
| maths-02 | 12.3 | 13 | chemistry-01 | 11.0 | 25 |
| maths-03 | 10.6 | 12 | chemistry-02 | 11.3 | 39 |
| maths-04 | 9.7 | 27 | chemistry-03 | 11.5 | 43 |
| maths-05 | 7.8 | 25 | chemistry-04 | 11.2 | 29 |
| maths-06 | 10.7 | 21 | chemistry-05 | 9.9 | 30 |
| physics-01 | 7.8 | 25 | chemistry-06 | 11.0 | 32 |
| physics-02 | 19.8 | 25 | chemistry-07 | 12.0 | 35 |
| physics-03 | 12.5 | 27 |  | |  |

## Ordering

"Place before" is the same query against a build with commit `4005ece4` reversed. A `-` there means the article was not among the 20 results. The expected article is a judgement made for this check.

| Query | Expected | Place before | Place now | First 10 now |
|---|---|---|---|---|
| DNA | DNA | - | 1 | DNA; DNA (cytosine-5)-methyltransferase 3A; DNA repair; DNA sequencing; DNA methylation; DNA profiling; DNA barcoding; DNA nanotechnology; DNA vaccine; DNA replication |
| Water | Water | - | 1 | Water; Water (journal); Water (data page); Water (classical element); Water (2006 film); Water politics; Water scarcity; Water security; Water pollution; Water purification |
| Gravity | Gravity | - | 1 | Gravity; Gravity (software); GRAVITY (Very Large Telescope); Gravity assist; Gravity anomaly; Gravity wave; Gravity current; Gravity bong; Gravity gradiometry; Gravity train |
| Evolution | Evolution | - | 1 | Evolution; Evolution (TV series); Evolution Day; Evolution & Development; Evolution of ageing; Evolution of birds; Evolution of bacteria; Evolution of brachiopods; Evolution Without Evidence; Evolution of Macropodidae |
| Cell | Cell (biology) | - | 1 | Cell (biology); Cell (processor); Cell culture; Cell nucleus; Cell cycle; Cell encapsulation; Cell signaling; Cell membrane; Cell adhesion; Cell cortex |
| Electron | Electron | - | 1 | Electron; Electron diffraction; Electron configuration; Electron mobility; Electron microscope; Electron crystallography; Electron scattering; Electron ionization; Electron shell; Electron hole |
| Theory | Theory | - | 1 | Theory; Theory (mathematical logic); Theory of Colours; Theory of forms; Theory of everything; Theory of impetus; Theory of computation; Theory of fructification; Theory of equations; Theory of regions |
| Photosynthesis | Photosynthesis | 1 | 1 | Photosynthesis; Artificial photosynthesis; Anoxygenic photosynthesis; Alarm photosynthesis; Aquatic photosynthesis; Evolution of photosynthesis; Joint Center for Artificial Photosynthesis; Fractionation of carbon isotopes in oxygenic photosynthesis; Photoautotroph; Emerson effect |
| Calculus | Calculus | - | 1 | Calculus; Calculus (Apostol books); Calculus ratiocinator; Calculus of variations; Calculus of structures; Calculus of functors; Calculus of constructions; Calculus of predispositions; Calculus Made Easy; Calculus on Euclidean space |
| Energy | Energy | - | 1 | Energy; Energy (psychological); Energy transition; Energy development; Energy conservation; Energy poverty; Energy harvesting; Energy law; Energy density; Energy Star |
| Light | Light | - | 1 | Light; LIGHT (protein); Light pollution; Light therapy; Light field; Light meter; Light tube; Light soaking; Light echo; Light cone |
| Atom | Atom | - | 1 | Atom; Atom (measure theory); Atom (Krauss book); Atom (programming language); Atom (order theory); Atom (Asimov book); Atom probe; Atom interferometer; Atom laser; Atom Computing |
| Protein | Protein | - | 1 | Protein; Protein folding; Protein phosphorylation; Protein domain; Protein engineering; Protein design; Protein targeting; Protein quality; Protein moonlighting; Protein C |
| Earth | Earth | - | 1 | Earth; .earth; Earth (2007 film); Earth (classical element); Earth (historical chemistry); Earth Day; Earth shelter; Earth Hour; Earth First!; Earth Optimism |
| Sun | Sun | - | 1 | Sun; Sun (heraldry); Sun dog; Sun path; Sun visor; Sun outage; Sun valve; Sun glitter; Sun Day; SUN domain |
| Moon | Moon | - | 1 | Moon; Moon (2009 film); Moon landing; Moon tree; Moon rabbit; Moon rock; Moon Treaty; Moon illusion; Moon Express; Moon dog |
| Carbon | Carbon | - | 1 | Carbon; Carbon (journal); Carbon (programming language); Carbon nanotube; Carbon sequestration; Carbon dioxide; Carbon cycle; Carbon accounting; Carbon tax; Carbon footprint |
| Oxygen | Oxygen | - | 1 | Oxygen; Oxygen toxicity; Oxygen cycle; Oxygen compounds; Oxygen storage; Oxygen effect; Oxygen evolution; Oxygen fluoride; Oxygen scavenger; Oxygen difluoride |
| Enzyme | Enzyme | - | 1 | Enzyme; Enzyme inhibitor; Enzyme kinetics; Enzyme catalysis; Enzyme promiscuity; Enzyme assay; Enzyme memory; Enzyme mimic; Enzyme activator; Enzyme repressor |
| Virus | Virus | - | 1 | Virus; Virus quantification; Virus classification; Virus crystallisation; Virus nanotechnology; Virus inactivation; Virus latency; Virus Research; Virus world hypothesis; Virus Evolution (journal) |
| Bacteria | Bacteria | - | 1 | Bacteria; Bacteria collective motion; Pathogenic bacteria; Bioluminescent bacteria; Magnetotactic bacteria; Hydrocarbonoclastic bacteria; Purple bacteria; Carcinogenic bacteria; Indicator bacteria; Denitrifying bacteria |
| Mathematics | Mathematics | - | 1 | Mathematics; Mathematics education; Mathematics Magazine; Mathematics and art; Mathematics and architecture; Mathematics Subject Classification; Mathematics Genealogy Project; Mathematics and God; Mathematics Made Difficult; Mathematics and artificial intelligence |
| Physics | Physics | - | 1 | Physics; Physics (Aristotle); Physics (magazine); Physics World; Physics Bowl; Physics First; Physics Essays; Physics Forums; Physics Today; Physics Education |
| Chemistry | Chemistry | - | 1 | Chemistry; Chemistry education; Chemistry set; Chemistry Europe; Chemistry World; Chemistry Letters; Chemistry International; Chemistry of photolithography; Chemistry on stamps; Chemistry Development Kit |
| Biology | Biology | - | 1 | Biology; Biology Today; Biology Letters; Biology & Philosophy; Biology of depression; Biology in fiction; Biology of trust; Biology by Team; Biology and sexual orientation; Biology of romantic love |
| Algorithm | Algorithm | - | 1 | Algorithm; Algorithm characterizations; Algorithm aversion; Algorithm selection; Algorithm IMED; Algorithm engineering; Euclidean algorithm; Genetic algorithm; Sorting algorithm; Lanczos algorithm |
| Matrix | Matrix (mathematics) | - | 1 | Matrix (mathematics); Matrix (protocol); Matrix (biology); Matrix (geology); Matrix (chemical analysis); Matrix mechanics; Matrix calculus; Matrix exponential; Matrix completion; Matrix multiplication |
| Vector | Vector (mathematics and physics) | - | 2 | Vector (molecular biology); Vector (mathematics and physics); Vector space; Vector bundle; Vector field; Vector soliton; Vector graphics; Vector calculus; Vector autoregression; Vector notation |
| Group | Group (mathematics) | - | 1 | Group (mathematics); Group (stratigraphy); Group (periodic table); Group testing; Group cohomology; Group selection; Group action; Group II intron; Group Hopf algebra; Group 14 hydride |
| Field | Field (mathematics) | - | 1 | Field (mathematics); Field (physics); Field (mineral deposit); Field propulsion; Field extension; Field experiment; Field line; Field cancerization; Field equation; Field Act |
| Ring | Ring (mathematics) | - | 1 | Ring (mathematics); Ring (chemistry); Ring laser; Ring system; Ring theory; Ring species; Ring homomorphism; Ring finger; Ring Nebula; Ring chromosome |
| Set | Set (mathematics) | - | 1 | Set (mathematics); Set (card game); Set (abstract data type); Set theory; Set function; Set packing; SET domain; Set identification; Set constraint; Set estimation |
| Function | Function (mathematics) | - | 1 | Function (mathematics); Function (biology); Function (computer programming); Function object; Function composition; Function model; Function pointer; Function application; Function overloading; Function point |
| Graph | Graph (discrete mathematics) | - | 2 | Graph (topology); Graph (discrete mathematics); Graph (abstract data type); Graph coloring; Graph theory; Graph homomorphism; Graph minor; Graph drawing; Graph flattenability; Graph automorphism |
| Python | Python (programming language) | 3 | 1 | Python (programming language); Python for S60; History of Python; LangChain; Cython; Unladen Swallow; Astropy; Hy (programming language); Comparison of deep learning software; Wildlife regulations in Florida |
| speed of light | Speed of light | 1 | 1 | Speed of light; Speed of light (cellular automaton); Variable speed of light; One-way speed of light; A Slower Speed of Light; Rømer's determination of the speed of light; Foucault's measurements of the speed of light; Timeline of special relativity and the speed of light; Fizeau's measurement of the speed of light in air; Invariant speed |
| general relativity | General relativity | - | 1 | General relativity; General Relativity (book); General relativity priority dispute; General Relativity and Gravitation; Congruence (general relativity); Horizon (general relativity); Alternatives to general relativity; Tests of general relativity; Introduction to general relativity; Mathematics of general relativity |
| periodic table | Periodic table | 1 | 1 | Periodic table; Periodic table of shapes; Periodic table of topological insulators and topological superconductors; Extended periodic table; Block (periodic table); Group (periodic table); Period (periodic table); History of the periodic table; The Periodic Table (Basher book); Periodic Videos |
| natural selection | Natural selection | 1 | 1 | Natural selection; Natural Selection (manuscript); Cosmological natural selection; Negative selection (natural selection); Adaptation and Natural Selection; Coloration evidence for natural selection; The Genetical Theory of Natural Selection; Fisher's fundamental theorem of natural selection; A Mathematical Theory of Natural and Artificial Selection; What Darwin Got Wrong |
| black hole | Black hole | - | 1 | Black hole; Black Hole (2015 film); Black hole thermodynamics; Black hole cosmology; Black hole starship; Black hole complementarity; Black hole bomb; Black Hole Initiative; Black hole information paradox; Black hole ringdown spectroscopy |
| plate tectonics | Plate tectonics | 1 | 1 | Plate tectonics; Plate Tectonics Revolution; Outline of plate tectonics; Plume tectonics; Lid tectonics; Geodynamics of terrestrial exoplanets; Tectonics; Solomon Sea plate; South Bismarck plate; Slab pull |
| Pythagorean theorem | Pythagorean theorem | 1 | 1 | Pythagorean theorem; Inverse Pythagorean theorem; Garfield's proof of the Pythagorean theorem; List of things named after Pythagoras; Bride's Chair; Pythagorean trigonometric identity; Pythagorean prime; Fermat's right triangle theorem; Pythagorean field; Sum of squares |
| Turing machine | Turing machine | 1 | 1 | Turing machine; Turing machine equivalents; Turing machine examples; Universal Turing machine; Post–Turing machine; Alternating Turing machine; Nondeterministic Turing machine; Decider (Turing machine); Quantum Turing machine; Probabilistic Turing machine |
| citric acid cycle | Citric acid cycle | 1 | 1 | Citric acid cycle; Isocitric acid; Tricarboxylic acid; Citric acid; Oxaloacetic acid; Methylcitrate cycle; Amphibolic; Mitochondrial matrix; Succinyl-CoA; Glyoxylate cycle |
| Python programming language | Python (programming language) | 1 | 1 | Python (programming language); Hy (programming language); Mojo (programming language); General-purpose programming language; Probabilistic programming; Strict programming language; Programming language reference; Non-English-based programming languages; Scientific programming language; TIOBE index |
| dna | DNA | - | 1 | DNA; DNA (cytosine-5)-methyltransferase 3A; DNA repair; DNA sequencing; DNA methylation; DNA profiling; DNA barcoding; DNA nanotechnology; DNA vaccine; DNA replication |
| general_relativity | General relativity | - | 1 | General relativity; General Relativity (book); General relativity priority dispute; General Relativity and Gravitation; Congruence (general relativity); Horizon (general relativity); Alternatives to general relativity; Tests of general relativity; Introduction to general relativity; Mathematics of general relativity |
| schrodinger equation | Schrödinger equation | 6 | 1 | Schrödinger equation; Schrödinger–Newton equation; Nonlinear Schrödinger equation; Logarithmic Schrödinger equation; Normalized solutions (nonlinear Schrödinger equation); Relation between Schrödinger's equation and the path integral formulation of quantum mechanics; Gausson (physics); Madelung equations; Schrödinger group; Schrödinger field |
| mobius strip | Möbius strip | 1 | 1 | Möbius strip; Tietze's graph; Klein bottle; Four Epigraphs after Escher; Recycling symbol; Möbius geometry; Möbius ladder; Solid Klein bottle; Möbius aromaticity; Non-orientable wormhole |
| poincare conjecture | Poincaré conjecture | 2 | 1 | Poincaré conjecture; Generalized Poincaré conjecture; Thurston elliptization conjecture; Manifold Destiny; Bing–Borsuk conjecture; Homotopy sphere; Spherical space form conjecture; List of things named after Henri Poincaré; Property P conjecture; Millennium Prize Problems |
| quantum | – | – | – | Quantum; Quantum (book); Quantum (journal); Quantum dot; Quantum computing; Quantum entanglement; Quantum mechanics; Quantum teleportation; Quantum cryptography; Quantum decoherence |
| Mercury | Mercury (element) | - | 2 | Mercury (planet); Mercury (element); Mercury (crystallography); Mercury (magazine); Mercury (programming language); Mercury (cipher machine); Mercury (metadata search system); Mercury methylation; Mercury transporter; Mercury Islands |
| Cell (disambiguation) | – | – | – | Cell and molecular biology; Filamentous haemagglutinin adhesin; Thermonatrite; Alveolus; List of exponential topics; Potato carboxypeptidase inhibitor; Procyclin; Index of protein-related articles; Index of physics articles (Q); Offspring |
| powerhouse of the cell | Mitochondria | 13 | 13 | Oxygen cascade; Stem cell laws and policy in China; London Centre for Nanotechnology; Biological system; MtDNA control region; MECR; Mitochondrial unfolded protein response; Mitochondrial encephalomyopathy; Rivian R2; Victimless Leather |
| why is the sky blue | Diffuse sky radiation | 5 | 5 | Cyanometer; Blue hour; Star Gazers (2026 season); Astoria Borealis; Diffuse sky radiation; Color of water; Green star (astronomy); Chappuis absorption; Optical phenomenon; Bad Astronomy |
| c | – | – | – | C++; C--; C (programming language); C Hydrae; C cap; C Capricorni; C Centauri; C Velorum; C Aquarii; C Scorpii |
| e | E (mathematical constant) | - | 2 | E (complexity); E (mathematical constant); E (programming language); E number; E Centauri; E Ophiuchi; E Nebula; E Carinae; E Velorum; E band (NATO) |
| the | – | – | – | The Zoist; The Barrier; The Hum; The Mosquito; The Ecologists; The Doughnut; The Solent; The Lorax; The Analyst; The Xenotext |
| qzxvbnq | – | – | – | (nothing) |

Also checked: at limit 100 the expected article is in the same place as at limit 20 for every query. The nonsense word returns nothing. No query failed or crashed. No article named by a query was missing from the packs (the mitochondrion article is titled "Mitochondria").

### Not first

| Query | Place | What is ahead | Why |
|---|---|---|---|
| Vector | 2 | Vector (molecular biology) | both disambiguated; fewer title words wins before length |
| Graph | 2 | Graph (topology) | same |
| Mercury | 2 | Mercury (planet) | longer article; a reasonable first result |
| e | 2 | E (complexity) | fewer title words |
| why is the sky blue | 5 | Cyanometer, Blue hour, and others | no title match: body ranking, which this fix did not change |
| powerhouse of the cell | 13 | Oxygen cascade, and others | same |

### Defect: the alphabet decides which longer titles are seen

`title_hits` reads titles beginning with "query " in byte order and stops after `limit` articles (`taken == limit` in `library/title_search.rs`). The other source, the title matches, contributes only the `limit` titles with the fewest words and longest bodies, of any class. A title beginning with the query that is in neither set is never considered, although the documented order puts it above every "other" match.

So capitalised second words and early letters get in: for "DNA", places 17 to 20 are "DNA Valley", "DNA adduct", "DNA bank", "DNA Day"; "DNA demethylation" and "DNA computing", which the documented order puts there, are absent. Comparing each shown list with the documented order computed over every title match, the first 10 differ for 11 queries:

| Query | Titles beginning with it | Missing from the first 10 |
|---|---|---|
| Evolution | 58 | of mammals, of cetaceans, of tetrapods, of primates, of lemurs |
| Mathematics | 36 | mastery, of apportionment, of bookmaking, of sudoku, in Ethiopia |
| Physics | 51 | outreach, engine, envy, education |
| Theory | 25 | of tides, of relativity, of sonics |
| Group | 59 | theory, scheme, ring |
| Cell | 69 | growth, division |
| Ring | 45 | strain, signature |
| Function | 23 | space, symbol |
| c | 24 | parity, space |
| Field | 41 | system |
| Graph | 60 | partition |

For "group", "theory" and "cell", "Group theory", "Theory of relativity" and "Cell wall" are not in the 20 results at all. The 20-result list is also not the start of the 100-result list for 24 of the 59 queries. The REM-022.2 note says the prefix scan is limited at 400 titles; in practice it is limited at `limit`.

Ignored test: `titles_beginning_with_the_query_are_chosen_by_the_order_not_the_alphabet` in `library/tests/title_ranking.rs`. A fix would consider every title beginning with the query before cutting (they are among the title matches, which are already all read and sorted, but classing them there would need each one's title, one row read each).

### Places 2 to 10

Good: multi-word names ("speed of light", "general relativity", "black hole", "Turing machine", "Pythagorean theorem", "schrodinger equation"), "DNA", "Water" after place 5, "quantum", "Enzyme", "Virus", "Carbon" after place 3.

Poor:

- **Disambiguated titles outrank everything that follows,** however slight: "Water (journal)" (123 words) is second for "water", "Gravity (software)" second for "gravity", "LIGHT (protein)" second for "light", ".earth" second for "Earth", and places 2 to 6 for "Atom" are five other things called Atom.
- **Any title beginning with the query outranks any other title:** "Gravity bong", "Sun visor" and "Theory of fructification" are listed while "Kinetic energy", "Stem cell" or "String theory" are not in the first 10.
- **One-letter and stop-word queries** give arbitrary lists (stars for "c", "The Zoist" for "the"). Nothing better is expected of them.

### Tie-break

What the library holds per article: title words, body words, and, in packs built since `8da2f612`, redirect titles (none in these 49). Incoming-link counts are not stored anywhere; getting them needs a pack or schema change.

Computed over every title match (not through the library), ordering each class by body length alone, without the title word count:

- Disambiguated titles: puts "Vector (mathematics and physics)" and "Graph (discrete mathematics)" first and moves "Water (journal)" from 2nd to 5th. None of the 18 queries computed got worse at first place. This is supported by the data. Ignored test: `the_longer_of_two_disambiguated_articles_comes_first`.
- Titles beginning with the query: mixed. Better for "gravity" (of Mars, of Earth, Probe B) and "evolution"; worse for "Mathematics" ("education in the United States") and "DNA" ("evidence in the O. J. Simpson murder case"). No change recommended on this evidence.

The number of redirects to an article is the obvious next signal to try once packs with redirect titles are built. It was not tested.

## Cost

Method: one process per query, which opens the library and searches twice with limit 20. Before the process starts, the database is dropped from the page cache with `posix_fadvise` (`fincore` showed 0 bytes resident). "Read" is what SQLite read from `library.sqlite` during the first search (`strace`, `pread64`); opening reads another 0.08 MB. Times are from a run without `strace`. "Before" is the same method with `4005ece4` reversed.

| Query | Title matches | Any-column matches | Read, before | Read, now | Reads, now | Cold, before / now | Repeat, before / now |
|---|---|---|---|---|---|---|---|
| DNA | 286 | 16,710 | 1.4 MB | 1.7 MB | 412 | 43 / 59 ms | 3 / 3 ms |
| water | 511 | 40,027 | 2.2 MB | 2.5 MB | 614 | 65 / 78 ms | 7 / 4 ms |
| theory | 1,223 | 33,911 | 2.1 MB | 2.3 MB | 564 | 72 / 76 ms | 10 / 4 ms |
| cell | 795 | 36,728 | 2.3 MB | 2.5 MB | 621 | 71 / 82 ms | 6 / 4 ms |
| photosynthesis | 8 | 1,785 | 2.8 MB | 2.9 MB | 705 | 102 / 109 ms | 8 / 6 ms |
| speed of light | 9 | 5,516 | 4.6 MB | 4.6 MB | 1,134 | 185 / 198 ms | 47 / 48 ms |
| why is the sky blue | 0 | 432 | 4.6 MB | 4.7 MB | 1,140 | 167 / 175 ms | 27 / 32 ms |
| powerhouse of the cell | 0 | 46 | 4.9 MB | 4.9 MB | 1,205 | 166 / 167 ms | 25 / 25 ms |
| quantum field theory zzzq | 0 | any word | 4.8 MB | 4.9 MB | 1,185 | 362 / 405 ms | 219 / 239 ms |
| the | 4,033 | 230,584 | 19.9 MB | 20.3 MB | 4,953 | 457 / 492 ms | 75 / 26 ms |

"quantum field theory zzzq" has a nonsense word so that no article has every word and the any-word fallback runs (the common-word rule applies to it).

With the apps' warm-up (`warm_search_index`, 5.1 MB) run first: DNA reads 0.9 MB (29 ms), "speed of light" 1.1 MB (75 ms), "the" 17.2 MB (323 ms).

R-022's figures for the old code (photosynthesis 3 MB, theory 4 MB and 180 ms, "speed of light" 13 MB and 116 ms, "the" 20 MB and 3 s) came from running search statements on the owner's 1.78 GB database, not from this entry point, so compare with the "before" column instead.

What still grows with the matches:

- **How often a word occurs anywhere.** "the" still reads 17 MB after the warm-up has read the length records. The likeliest reading is that the title-only match walks the word's whole index entry, body occurrences included; this was not isolated.
- **Title matches:** one length record each, then a sort. About 3 MB of the 20 MB for "the" (the difference the warm-up makes).
- **Body matches, when the titles do not fill the limit:** bm25 over every one. "speed of light" repeats at 48 ms; the any-word fallback repeats at 239 ms.

The fix adds up to 0.4 MB to a cold search (the title lookups); repeat times are about the same or lower. NVMe times say nothing about the card in the phone: the reads are mostly 4 KiB and one at a time, so REM-022.3 on the A54 is still needed.

## Remaining

- Fix the prefix truncation; decide the disambiguated tie-break.
- The same query set and cold and warm costs on the A54, card and internal storage.
- Redirect titles and lock contention (REM-022.4/.5).
