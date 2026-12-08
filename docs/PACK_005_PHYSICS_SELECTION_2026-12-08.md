# PACK-005: the physics selection and series (2026-12-08)

Physics is the second subject of the owner's complete maths and science series, after maths (`PACK_005_MATHS_SELECTION_2026-12-05.md`). It uses the same method and tools, on the same enwiki 20261101 tables. The owner started it on 2026-12-08.

## The steps

1. **Tags:** `wiki-pack resolve-project-tags … physics` gives 24,517 articles, of these classes:

   | Class | Articles |
   |---|---|
   | FA | 62 |
   | FL | 10 |
   | A | 8 |
   | GA | 208 |
   | B | 1,404 |
   | C | 4,927 |
   | Start | 11,539 |
   | Stub | 6,063 |
   | List | 333 |

   This took 13 min on the microSD card.
2. **Tree:** `resolve-dump-topic --depth 5 --limit 200000 … Category:Physics` reached 8,641 categories and 166,757 articles in 31 min. Its 8,625 non-hidden categories, chosen the same way as for maths, went to the next step.
3. **Mostly-tagged rule:** `add-mostly-tagged` uses the defaults: at least 50% of a category's articles tagged, and at least 3 tagged.
   - 1,244 categories qualify. They add 10,470 untagged articles, for 34,987 in all.
   - 131,314 untagged articles are left out.
   - This took 8 min.
4. **No biographies:** articles tagged by WikiProject Biography are removed, as for maths (owner, 2026-12-05). That leaves 20,702.
5. **No maths overlap:** articles already in the maths selection (`maths-d5-no-bio.pages.tsv`) are removed. The owner decided this on 2026-12-08, since search covers every installed pack. That leaves **18,351 articles**:
   - 13,852 tagged;
   - 4,499 added by the rule.

The manifest `measure/physics/physics-d5-no-bio-no-maths.pages.tsv` has SHA-256 `c5556b89953d38f605a774f7c5a4c1333ec5a27af53e167da4b72e492865b6b2`. It is on the build card, not in git, together with every step's output and `measure.sh`, which ran steps 1–3.

## Review

**Added by the rule:** the largest groups (after steps 4–5) are:

| Category | Articles |
|---|---|
| Acoustics | 100 |
| Spectroscopy | 94 |
| Fluid dynamics | 92 |
| Optics stubs | 64 |
| Physics journals | 59 |
| Crystallography | 59 |
| Astrophysics | 56 |
| Thermodynamics | 53 |

- **On-topic samples:** *Van der Waals force*, *Porosity*, *Standing wave ratio*, *Outgassing*, *Mass photometry*, *X-ray fluorescence holography*.
- **Oddities seen:** *Radial tire* (Friction), *Spray foam* (Heat transfer), *LIGO (film)* and *Orbison illusion*.
- **Astronomy:** some astronomy comes in too, such as *Galaxy* and *Variable star*. By the overlap rule it stays in physics and is not repeated in earth and space.

**Left out:** 118,672 non-biography articles.
- 38,589 of them are tagged by another core project (for example *Butanol*, *Slab pull* and *160 Una*), so later subjects take them.
- Almost all of the other 80,083 are off topic: missiles, satellites, places, medicine, Atomic Energy Acts.
- A few physics-related articles are among them, such as *International Atomic Time*, *Time smearing*, spectrometer articles and *Atomic layer etching*. The plan's third signal (articles linked by many in-scope articles, listed for review) is meant to find these. It has not been run for maths either, and is left for later, across all subjects.

The review lists are in the git-ignored `tmp/physics-review/`:
- `added-by-category.md`;
- `left-out-untagged-by-any-core-project.txt`.

The owner approved the selection and the build on 2026-12-08.

## The series

`wiki-pack split-series --image-width 500 … enwiki en 2026-11-01 enwiki-physics Physics` wrote `series-physics-500/` on the card:
- **46 packs** of at most 500 articles, from all 19 dump members;
- no article is outside every member.

The detached driver `enwiki-20261101/build-physics.sh` is the maths driver with its series, log (`build-physics.log`), stop file (`build-physics.stop`) and prepare-output names changed. It started at 2026-12-08 08:35. As with maths, it:
- downloads and verifies one member at a time;
- builds its packs as resumable `wiki-pack job` runs;
- deletes the member once all of that member's packs are built and verified.
