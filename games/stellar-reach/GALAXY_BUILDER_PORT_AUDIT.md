# GalaxyBuilder C++ → Rust port audit

Audit date: 2026-12-20  
Reference repository: [guilhermehenschel/GalaxyBuilder](https://github.com/guilhermehenschel/GalaxyBuilder)  
Reference branch: `main`  
Rust test branch: `stellar-reach-galaxy-test`

## Scope and active C++ implementation

The active C++ generator is `modules/GalaxyFactories/src/GalaxyGenerator.cpp`, declared in `modules/GalaxyFactories/include/ggh/modules/GalaxyFactories/GalaxyGenerator.h`. Its shared constants and enums are in `modules/GalaxyCore/utilities/include/ggh/modules/GalaxyCore/utilities/Common.h`; parameters are in `modules/GalaxyFactories/include/ggh/modules/GalaxyFactories/Types.h`.

The repository also contains an older-looking `src/GalaxyGenerator.cpp` tree, but the root `CMakeLists.txt` builds `modules/` and `app/`; it does not add that root `src/` directory. This port therefore follows the modular `GalaxyFactories` implementation, not the unused legacy source tree.

This is a port of the **procedural galaxy generator**, not a port of the entire Qt application.

## Translation checklist

| Original C++ generator behavior | Rust port status |
|---|---|
| Spiral placement and arm progression | Ported |
| Elliptical placement | Ported |
| Ring placement | Ported |
| Cluster placement | Ported |
| Minimum-distance validation | Ported, then deliberately strengthened in the Rust test branch |
| Original attempt caps and possible shortfall | Kept as a C++ reference finding; replaced by exact-count retries in the Rust improvement phase |
| Star-type probabilities/thresholds | Ported |
| System-size probabilities/thresholds | Ported |
| Planet-count rules by system size | Ported |
| Planet types, names, size, mass, moons and temperatures | Ported |
| Nearest-neighbor travel-lane selection | Ported; supplemented with a bidirectional connectivity backbone in the Rust test branch |
| Original default dimensions and generation parameters | Ported |
| Seed value of zero means generate a random seed | Ported, but with a different RNG engine |
| Interactive map pan and zoom | Ported in the test window |
| System-name / travel-lane display toggles | Ported |
| Influence-radius display toggle | Ported in the test window |
| Basic system click selection and a small selection label | Partially ported; the original property/details panel is not |
| PNG export | Not ported |
| Original Qt/QML MainWindow and GalaxyController | Not ported |
| Full system/planet property dialogs and ViewModels | Not ported |
| Faction editor, faction models and faction management | Not ported |
| XML import/export and QML exporter | Not ported |
| Save/load | Not in the original README's current feature list; it is listed as future work |

The test application now starts with a resizable settings panel at approximately one third of the window and the galaxy canvas in the remaining two thirds. The panel includes the original dimensions and spiral/density control ranges, the Stellaris-inspired size presets, and Custom 10–1,000 systems. The map uses a uniform aspect-preserving fit, left-drag panning, pointer-centered wheel zoom, reset, system labels, lanes, influence circles and basic selection.

## Rust improvement phase (test branch only)

The following changes deliberately go beyond a literal translation. They are isolated in `stellar-reach-galaxy-test`; the production generator is not used as a foundation.

1. **Exact system count with explicit failure.** The Rust port starts with a spacing target no greater than the C++ 50-unit minimum, retries placement with the spacing reduced by a factor of 0.85, and stops at 8 units. It returns exactly the requested count or an `InsufficientPlacement` error; it no longer silently accepts a shortfall or bypasses the spacing predicate. The actual accepted threshold is exposed as `PortGalaxy::effective_min_system_distance` and displayed in the test window.
2. **Dense spiral placement.** Spiral progress values are sampled in randomized order within each arm instead of filling fixed progress slots from the center outward. Arm jitter widens with the requested population per arm. This prevents a blocked early slot from stopping later placements while keeping the configured arm quota.
3. **Connected hyperlane network.** The original 2–4 nearest local links within 150 units are still generated. A deterministic Prim minimum-spanning tree then ensures global connectivity. Each backbone relation is available in both directions; existing local links that belong to the tree are marked instead of duplicated. Backbone links may exceed 150 units and are visually highlighted separately from local links. The MST adds no random draws, so it does not perturb star or planet generation.

These improvements intentionally change the C++ generator's placement/connection output. They are measured against the original source findings below rather than presented as byte-for-byte translation behavior.

## Known compatibility difference

The C++ generator uses `std::mt19937`, `std::uniform_real_distribution<double>` and `std::uniform_int_distribution<int>`. The Rust port currently uses Moltke's deterministic SplitMix64 `DeterministicRng`, with a 53-bit float conversion and an unbiased integer range.

Consequences:

- A non-zero Rust seed is repeatable inside the Rust port.
- The same numeric seed does **not** produce the same coordinates or properties as the C++ program.
- Different C++ standard-library implementations may also map uniform distributions differently even when they use the same MT19937 engine.

This is an identified porting gap, not a claimed bug fix. A dedicated MT19937 compatibility implementation and cross-language golden tests should be a separate follow-up before claiming seed-for-seed parity.

## Findings in the author's source and tests

The author's README does not contain a dedicated known-bugs section. The repository currently has no GitHub Issues (the all-issues API returned an empty list). The README does list future enhancements: save/load, more realistic stellar distribution, empire borders, resource distribution, 3D visualization, animation and networking.

The C++ source and tests do, however, reveal several behaviors worth preserving during the translation phase and reviewing during a later improvement phase:

1. **System counts are not guaranteed to be exact.** Each placement algorithm has a cap of `systemCount * 10` attempts, and cluster placement has a separate cap per cluster. The author's tests explicitly allow a shortfall: at least 90% for the spiral count test and at least 80% for the all-shapes test. The Rust test suite now includes the 80% all-shapes tolerance and parameter-effect tests.
2. **The 50-unit minimum separation is a soft limit.** Spiral placement accepts a candidate after `attempts > systemCount * 3`; elliptical, ring and cluster placement use `attempts > systemCount * 5`. Those fallbacks bypass the normal spacing check. Close pairs can therefore exist by design in difficult placements.
3. **The original C++ spiral-arm input is fractional, but the implementation truncates it for the arm loop.** The QML slider allows increments of 0.5, while C++ casts `spiralArms` to an integer for the arm count and divides the base angle by the original floating-point value. Values such as 2.5 therefore have surprising geometry. The Rust improvement branch replaces this with an integer `u32` arm count and a whole-number 1–6 slider, so the loop count and angular divisor use the same value. This is an intentional fix, not byte-for-byte UI parity.
4. **The original C++ probability buckets are off by one.** The source draws an integer from the inclusive range 0–100, then uses thresholds such as `rand < 95`. That makes the final system-size bucket 6/101 values (not 5%), the Black Hole bucket 2/101 (not 1%), and the Toxic planet bucket 4/101 (not 3%). The Rust test port now corrects categorical probabilities to exact 0–99 buckets matching the documented percentages: star types 50/25/10/7/5/2/1, system sizes 40/35/20/5, and planet types 35/15/15/10/10/7/5/3. Other 0–100 uses (planet counts, moons and cluster counts) remain separate and unchanged.
5. **The travel-lane graph is not guaranteed to be connected.** Each system connects to 2–4 of its nearest systems only when they are within the 150-unit limit. There is no global connectivity pass in the C++ generator, and the author's tests check that lanes exist and reference valid systems, not that the whole graph is connected.
6. **Lane generation is quadratic.** The generator scans every other system for every system, then sorts the in-range distances. This is straightforward for the documented 1,000-system ceiling but is an obvious optimization candidate later.
7. **Parameter validation is sparse in C++.** The generator does not validate zero/negative dimensions or invalid spiral-arm values before using them. The Rust port rejects system counts outside the documented 10–1,000 range and invalid dimensions/arm counts; the UI also constrains the ordinary parameter ranges.
8. **The author's own tests use one system, despite the documented/UI minimum of ten.** `test_GalaxyGenerator_Full.cpp::EdgeCaseParameters` sets `systemCount = 1` and expects a valid GalaxyModel. The Rust API currently rejects values below ten to match the public 10–1,000 setting. The GUI requirement is satisfied, but this internal C++ edge case is not yet a 1:1 API match and should be decided explicitly.
9. **The C++ class wrapper is not reproduced as an object API.** The active C++ class has `setParameters`, `getParameters`, `setSeed` and `generateGalaxy()` methods, plus an unused `generateSpiralPosition()` helper and `GenerationParameters::toXml()`. The Rust test implementation passes a parameter struct to a standalone `generate()` function. This preserves the active generation path and inputs but not the C++ class API or parameter XML method.


The C++ root project declares CMake 3.24 in `CMakeLists.txt`, while the build guide and CMake module guide say 3.25+ is required. This is a build-documentation/version discrepancy; it does not affect the Rust generator port.

## Test coverage status

The Rust tests currently cover:

- documented 10–1,000 count boundaries and original default parameter values;
- exact counts for all four shapes at 200, 400, 600, 800 and 1,000 systems;
- pairwise system spacing against the effective threshold reported by the generator;
- reproducibility for a fixed Rust seed;
- all four shapes and coordinate bounds;
- planet property and orbital-order sanity;
- unique travel-lane IDs and valid lane endpoints;
- local travel-lane distance limits;
- exactly N−1 unique backbone relations, bidirectional backbone edges and graph-wide reachability for all four shapes;
- positive integer spiral-arm validation, arm count and tightness affecting the distribution;
- core/edge settings affecting the radial spread.

Still recommended before considering the generator improvements complete:

- run deterministic golden cases against a compiled C++ reference on the same parameter sets;
- add distribution-frequency tests with explicit tolerances, so the inclusive 0–100 probability issue is visible and the chosen target percentages are documented;
- define fractional spiral-arm semantics and add regression cases for non-integer values;
- test the adaptive-spacing lower bound with deliberately over-dense or very small maps, including the explicit failure result;
- record backbone length distribution and check that the new long links do not create undesirable cross-galaxy shortcuts;
- compare local-link density and total edge counts against the C++ generator at 200–1,000 systems;
- profile the O(N²) local lane scan and Prim backbone at the documented 1,000-system ceiling;
- add a dedicated C++-compatible MT19937 adapter and cross-language golden tests before claiming seed-for-seed parity.

## Suggested next improvement order

1. Correct and statistically test the star, system-size and planet-type probability buckets.
2. Replace the fractional spiral-arm slider with a clearly defined integer arm count, or explicitly support fractional semantics without truncation.
3. Decide whether the Rust test port should use a dedicated MT19937 adapter to match the C++ random engine as closely as possible without changing Moltke's global replay/save RNG.
4. Compare local-lane density and backbone shortcut lengths against the C++ reference; tune only from measured results.
5. Profile placement and lane construction at 200–1,000 systems before introducing spatial indexing or other performance optimizations.

The exact-count/adaptive-spacing and connected-backbone improvements described above have already been implemented in this test branch. They are not yet integrated into the stable production generator.

## Additional findings in the original Qt/QML application

These are application/UI findings, not changes to the procedural generator:

1. **System marker-size enum mapping is off by one.** `SystemSize` is declared in `GalaxyCore/utilities/Common.h` as `Small=0, Medium=1, Large=2, Huge=3`. `StarSystemViewModel::systemSize()` exposes that enum value directly as an integer. However, `SystemNode.qml::getSystemRadius()` interprets 0 as Tiny, 1 as Small, 2 as Medium, 3 as Large and 4 as Huge. Therefore Small renders as Tiny, Medium as Small, Large as Medium and Huge as Large; the Huge visual case is never reached. This is a confirmed original visualization bug.
2. **Seed display has an explicit TODO.** `ParameterPanel.qml` initializes its Seed SpinBox with the literal `value: 0` and comments `TODO: Add seed property to GalaxyController`. Although changing the SpinBox calls `setGenerationSeed(value)`, the displayed value is not bound to the controller's current seed.
3. **Two management controls are unfinished.** `ParameterPanel.qml` disables “Manage Systems” with `TODO: Implement system management` and disables “Trade Routes” with `TODO: Implement trade route management`.
4. **Faction creation needed a documented fix.** `FACTION_CREATION_ENHANCEMENT.md` records a previous issue where faction creation needed to retain a valid reference to its selected homeworld system. The author documents a new ViewModel method, signal changes and a unit test for the homeworld link. This is part of the faction subsystem, not the galaxy-generation port.
5. **The test suite has some weak/randomized assertions.** `test_planet_generation.cpp::PlanetTypeDistributionIsRealistic` generates one small sample and its final assertion counts every defined planet type into either the “rocky” or “gas giant” group, making the final condition too weak to prove a realistic distribution. `GasGiantsHaveMoreMoons` also bases a statistical expectation on one randomly generated system, so its result can depend heavily on the seed/sample. These tests should use a fixed seed and larger samples with explicit tolerance bands in a later testing pass.
6. **Faction detail edits are not saved to the model yet.** `FactionDetailView.qml` contains `TODO: Save to model` before it emits the UI update signal.
7. **Faction resource management is unfinished.** `FactionListItem.qml` and `FactionListItem_New.qml` log the request and contain `TODO: Implement resource management`.
8. **Faction system types use a placeholder.** `modules/GalaxyFactions/viewmodels/src/SystemViewModel.cpp` comments that the System model does not expose a type property and returns a placeholder pending model support.
9. **Faction XML export omits homeworld/controlled-system references.** `FactionXMLExporter.qml` contains `TODO: Add homeworld/controlled systems here when system assignment is implemented`.
10. **Exporting only selected star systems is not implemented.** `ImportExportManager.qml` explicitly reports that selected-system export is unavailable and directs the user to Export All.

## Porting boundary reminder

The current task ports and evaluates the modular C++ galaxy generator. The Qt app's QML controls, system marker art, detail/property dialogs, faction editor, XML import/export and PNG export are not part of the generator algorithm itself. The standalone Rust viewer reproduces the relevant generator controls and basic map interactions; it does not claim to be a full replacement for the author's Qt application.

