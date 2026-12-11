# Rust rewrite playbook

This note distills primary-source lessons from successful Rust replacements and applies them to this ActivityWatch rewrite. It is deliberately not a celebration of rewrites: the strongest teams rewrote only when a measurable architectural constraint made incremental improvement insufficient.

## Sources

1. Zed Industries, [Leveraging Rust and the GPU to render user interfaces at 120 FPS](https://zed.dev/blog/videogame), March 2023.
2. Zed Industries, [We Have to Start Over: From Atom to Zed](https://zed.dev/blog/we-have-to-start-over), February 2024.
3. Discord, [Why Discord is switching from Go to Rust](https://discord.com/blog/why-discord-is-switching-from-go-to-rust), February 2020.
4. Dropbox, [Rewriting the heart of our sync engine](https://dropbox.tech/infrastructure/rewriting-the-heart-of-our-sync-engine), March 2020.
5. Dropbox, [Testing sync at Dropbox](https://dropbox.tech/infrastructure/-testing-our-new-sync-engine), April 2020.
6. Figma, [How Mozilla's Rust dramatically improved our server-side performance](https://www.figma.com/blog/rust-in-production-at-figma/), May 2018.
7. ActivityWatch, [aw-server-rust README](https://github.com/ActivityWatch/activitywatch/tree/master/aw-server-rust), current upstream implementation notes.

## Lessons

### 1. Rewrite the bounded hot path, not the brand

Discord rewrote the Read States service because it sat in the product hot path and suffered latency spikes caused by Go garbage collection pauses. Figma rewrote multiplayer synchronization because one slow TypeScript operation blocked a worker and garbage collection caused unpredictable latency. Neither used Rust as a general aesthetic preference.

Application here: the highest-leverage split is compatibility core versus native replacement surface. The datastore/query/server/transform logic is a mature upstream Rust implementation, so this project vendors it rather than writing a subtly incompatible second copy. The actual rewrite work is the Rune-native interface, native watchers, shell/lifecycle integration, packaging, validation, and measured performance.

### 2. Preserve black-box contracts before replacing internals

Discord's replacement had to preserve service behavior under heavy existing traffic. Dropbox emphasized deterministic testing because obscure filesystem corners always appear in the wild. ActivityWatch's public contract is smaller but real: buckets, events, heartbeat semantics, timestamps and durations, CORS-enabled localhost REST endpoints, and watcher bucket naming.

Application here: the vendored `aw-server-rust` crates preserve the wire event shape, fractional-second duration serialization, bucket metadata, nanosecond range storage, heartbeat merge semantics, query language, import/export behavior, and REST endpoints. Watchers and the UI talk through the same REST client rather than private memory shortcuts.

### 3. Measure the reason for the rewrite

Zed's target was concrete: within the frame deadline, preferably at high refresh rates. Discord compared latency distributions and GC spikes. Figma targeted parallel processing and lower memory/resource usage. Dropbox cared about correctness, maintainability, and scale as much as throughput.

Application here: the migration plan must record baseline and replacement numbers before calling parity: memory at idle, event insertion throughput, query latency over a year-sized database, UI frame behavior, and cold-start time. The scaffold establishes seams that make those measurements possible; it does not yet claim full performance parity.

### 4. Do not transliterate the old implementation

Zed tried incremental combinations first and eventually accepted that Electron and generic retained graphics could not meet the target. Figma did not keep every Node responsibility in Rust: network handling remained in Node while Rust owned the hot synchronization core. Dropbox's rewrite fixed the data model rather than reproducing Sync Engine Classic's permissive inconsistencies.

Application here: this project does not transliterate the Vue implementation widget-by-widget or rewrite a proven datastore merely because it is upstream code. It uses ActivityWatch's existing Rust implementation as the compatibility core, then builds replacement-native modules around deep seams: the embedded server, canonical query/client access, small native watchers, and `aw-app` as the Rune shell.

### 5. Build validation into the architecture

Dropbox required deterministic reproducible randomized testing, not brittle flaky tests. Zed's rendering approach used data-driven primitives that could be reasoned about and specialized. Rune similarly supports headless snapshots and element-tree inspection.

Application here: behavior tests live at public seams:

- vendored `aw-models`/`aw-transform`/`aw-query`/`aw-datastore`: upstream compatibility tests.
- embedded server plus `aw-client-rust`: REST-level integration semantics.
- watcher binaries: platform abstraction behavior through REST payload shape.
- `aw-app`: Rune scenes/headless rendering against oracle fixtures and upstream screenshots.

### 6. Roll out incrementally with escape hatches

Dropbox treated replacement of a client sync engine as a high-risk migration, requiring careful testing and rollout. Discord scoped the first migration to one service. Figma kept a hybrid boundary instead of forcing Rust into areas where its async ergonomics did not fit at the time.

Application here: the replacement can coexist with upstream ActivityWatch. `aw-app` can connect to an external server with `--server`, while its embedded server remains localhost-only. Watchers are independent binaries, so each can be adopted or replaced independently.

### 7. Respect compile-time and operational costs

The successful teams accepted Rust for control and predictable runtime behavior, but compile times, developer ergonomics, immature libraries, and organizational split are real costs. The right response is modular boundaries and small binaries, not pretending the cost does not exist.

Application here: the workspace separates vendored compatibility crates, watcher binaries, and the Rune application. This permits backend tests without depending on watcher platform code and keeps the large Rune GPU dependency graph isolated in `aw-app`. Debug artifacts are size-limited because shared-agent validation can otherwise exhaust the VM disk.

## Non-goals inferred from the playbook

- Do not claim a full ActivityWatch replacement until every inventory row is implemented or explicitly documented as blocked.
- Do not copy upstream implementation details when they exist only because of a prior framework.
- Do not claim performance wins without measurements.
- Do not bypass compatibility seams inside the app.
- Do not make Rust adoption itself the product requirement.

## Immediate rewrite rules

1. Every user-visible migration unit must preserve an observable ActivityWatch contract.
2. New modules must expose small public surfaces and hide platform/schema/framework details.
3. A slice is done only when tests exercise its public seam and the result can run locally.
4. Performance claims require before/after measurements.
5. Platform-specific watcher behavior must remain inside watcher crates.
6. The Rune app must remain a native shell over the API, not a second hidden data model.
