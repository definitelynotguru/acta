# Rust + Rune architecture

## Goal

Build a complete local-first ActivityWatch replacement in Rust with a native Rune interface, preserving the observable contracts that existing watchers, exports, queries, and analysis tools use. The acceptance target is upstream ActivityWatch behavior and the upstream web UI's near-visual parity, not a reinterpretation or a reduced dashboard.

## Architecture decision

The production upstream Rust server/datastore/query/transform/client crates are vendored as the compatibility core. This follows the successful-rewrite playbook: replace the surfaces where Rust + Rune adds leverage, but do not write a second subtly incompatible implementation of a mature black-box contract.

New work concentrates on:

1. a Rune-native application shell and page/visualization port;
2. native watcher binaries and platform behavior;
3. embedded server lifecycle, tray/module management, packaging, and permissions;
4. oracle-backed behavioral, visual, performance, and migration validation.

## Shape

```text
platform inputs
    |
    | native active-window / idle backends
    v
aw-watcher-window      aw-watcher-afk
    \                  /
     \ aw-client-rust /
      \             /
       v           v
 embedded vendored aw-server <---- external compatible tools
       |
 vendored aw-datastore / SQLite
       ^
       |
 aw-app (Rune shell, through aw-client-rust and canonical queries)
```

## Workspace modules

### Vendored compatibility core

`vendor/aw-server-rust` contains upstream `aw-models`, `aw-transform`, `aw-query`, `aw-datastore`, `aw-client-rust`, `aw-server`, and `aw-sync` at the recorded provenance commit. These crates own:

- wire models and fractional-second duration compatibility;
- bucket/event/heartbeat semantics;
- SQLite schema, migrations, overlap clipping, compaction, and locking;
- the ActivityWatch query language and transforms;
- import/export/settings/sync/server endpoint behavior;
- canonical query builders used by the interface.

Compatibility fixes should prefer upstream patches or clearly documented local deltas in `vendor/aw-server-rust/PROVENANCE.md`.

### `aw-app`

The Rune-native application. Its responsibilities are deliberately narrow:

- embed and supervise the vendored server;
- load server state through `aw-client-rust` off the UI thread;
- build canonical ActivityWatch queries instead of maintaining a parallel data model;
- render upstream-equivalent routes, controls, visualizations, and state;
- provide native tray/lifecycle integration.

The central data seam is `CoreData`, plus query-shaped activity results. Page modules own page-local interaction state. The app must not write directly to SQLite.

### Watcher crates

`aw-watcher-window` and `aw-watcher-afk` are independent binaries using the public REST seam. Platform-specific capture details stay inside the watcher crates. Heartbeat cadence, exclusion, privacy, retry, logging, and offline-queue behavior must follow upstream watchers.

## Contract decisions

### Server compatibility

The embedded server is the vendored upstream Rocket server, not an approximation. The integration seam is small: configuration, loopback binding, datastore path, reader registration, startup readiness, and controlled shutdown live in `aw-app/src/server.rs`.

### Canonical queries

Activity aggregation must use the canonical query builders in `aw-client-rust::queries`, with classes loaded through the upstream-compatible settings parser. Ad hoc summing of raw window events is fixture/demo behavior only, not final parity behavior.

### Native routing

Upstream browser URLs are represented by the internal `Route` enum because Rune is a native shell rather than a webview. Every upstream route still needs an equivalent deep-linkable internal representation and state restoration behavior where the upstream UI supports it.

### Visual fidelity

Oracle screenshots in `docs/oracle-screenshots` are the visual reference. Rune scenes are rendered headlessly and normalized for retina-scale output before comparison. Pixel diff metrics are a regression signal, not proof of parity; layout, typography, spacing, controls, states, interaction, and content coverage are reviewed separately.

## Validation seams

Pre-agreed public seams:

1. vendored upstream crate test suites;
2. embedded server through blocking `aw-client-rust` calls;
3. canonical query results over deterministic fixtures;
4. export/import roundtrips;
5. watcher heartbeat sequences through the request queue and REST API;
6. Rune headless scene PNGs and element trees;
7. paired upstream/Rune visual comparisons;
8. platform watcher and lifecycle smoke tests.

Tests should exercise these seams rather than private implementation details.

## Migration phases

### Phase 0: research and inventory, complete

- Rust replacement lessons distilled in `docs/rust-rewrite-playbook.md`.
- Upstream parity inventory recorded in `docs/parity-matrix.md`.
- Upstream Rust implementation chosen as compatibility core.

### Phase 1: compatibility core integration, complete

- Vendored server embedded in-process.
- Temporary database injection for tests.
- Startup readiness and controlled shutdown.
- REST/heartbeat/query smoke and contract tests.
- Canonical desktop query integration.

### Phase 2: Rune UI parity, near-complete

- All upstream routes represented.
- Shared-VM implementation fan-out across disjoint page groups.
- Visual oracle capture/render/compare tooling.
- Remaining work: deepest interaction/focus/accessibility fidelity, platform-specific visual details, and validation on real desktop matrices.

### Phase 3: watcher and lifecycle parity, near-complete

- Window and AFK watcher implementation fan-out.
- Tray, module manager, restart/backoff, logging, autostart, notifications, permissions, and packaging surfaces are implemented.
- Remaining work: real cross-platform runtime matrices, signing/notarization, installer execution, and long-running watcher validation.

### Phase 4: ecosystem compatibility

- Import/export and sync workflows.
- Browser/editor/input producer compatibility.
- Settings migrations and privacy behavior.
- External watcher/module discovery.

### Phase 5: measured replacement decision

Measure before calling the rewrite a replacement:

- idle memory and CPU while watchers run;
- heartbeat insert throughput;
- canonical query latency over realistic data volume;
- cold start;
- UI frame behavior;
- database size growth;
- crash/restart behavior.

Upstream remains the baseline. Success means preserving contracts while materially improving native integration, resource behavior, or UI quality without regressing compatibility.

## Key risks

1. ActivityWatch's ecosystem is much larger than its server API.
2. Rune is young; missing interaction/text/vector capabilities must be documented precisely enough for upstream issues.
3. Platform capture behavior varies sharply across macOS, Windows, X11, and Wayland.
4. Visual parity requires interaction and state parity, not just similar static screenshots.
5. Sharing one cargo target across parallel agents can exhaust disk if debug artifacts are unrestricted; development profile settings intentionally limit debug information.
6. Privacy-sensitive titles and application data require exact upstream filtering/redaction behavior and careful logs.
