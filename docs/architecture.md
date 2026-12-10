# Rust + Rune architecture

## Goal

Build a local-first ActivityWatch replacement in Rust with a native Rune interface, while preserving the observable contracts that let existing watchers and analysis tools interoperate with ActivityWatch servers.

This is not yet a full upstream parity claim. It is the architectural scaffold and first vertical slice.

## Shape

```text
platform inputs
    |
    | active-win-pos-rs / user-idle
    v
aw-watcher-window      aw-watcher-afk
    \                  /
     \   aw-client   /
      \             /
       v           v
        aw-server  <---- external compatible tools
             |
          aw-store
             |
          SQLite
             ^
             |
 aw-app (Rune native shell, through aw-client)
```

## Crates

### `aw-core`

Owns the shared data shape and pure semantics:

- `Bucket`
- `Event`
- `Usage`
- REST `Info` and query request/response shapes
- heartbeat merge rules
- duration wire compatibility

It contains no SQLite, HTTP, filesystem, OS, or UI dependencies. This keeps the rules cheap to test and reusable in every binary.

### `aw-store`

Owns persistence and query behavior behind a small synchronous interface. Callers pass domain objects; the module hides:

- SQLite schema and migrations
- nanosecond integer encoding
- overlap/range clipping
- heartbeat row coalescing
- indexes
- bucket metadata maintenance

The first implementation intentionally uses the proven ActivityWatch storage shape: `(starttime, endtime)` nanosecond integers plus JSON event payloads.

### `aw-server`

Owns the localhost REST seam. It exposes the ActivityWatch-compatible core endpoints needed by the first slice:

- `GET /api/0/info`
- `GET/POST/DELETE /api/0/buckets/...`
- `GET/POST /api/0/buckets/{id}/events`
- `POST /api/0/buckets/{id}/heartbeat`
- `GET /api/0/buckets/{id}/events/count`

The server binds to localhost by default. `aw-app` embeds it, but watchers still use HTTP, so the app does not bypass the compatibility contract.

The full upstream query language, settings API, import/export surface, API explorer, access-token controls, and sync features are future compatibility work. `/api/0/query` currently returns an explicit `501` rather than silently accepting a wrong interpretation.

### `aw-client`

Small blocking HTTP client used by watchers and by background UI workers. It hides endpoint paths and percent-encoding while preserving ActivityWatch semantics. Blocking I/O is intentional in this slice: watcher loops are simple and Rune's `Latest` worker pool is designed to run blocking work off the UI thread.

### `aw-watcher-window`

Native active-window watcher using `active-win-pos-rs`. It emits `currentwindow` events in the upstream shape:

```json
{"app":"Application","title":"Window title"}
```

Heartbeat pulse time follows upstream watcher guidance: `max(1.5 * poll_time, poll_time + 1)` seconds.

### `aw-watcher-afk`

Native idle watcher using `user-idle`. It emits `afkstatus` events:

```json
{"status":"afk"}
```

or:

```json
{"status":"not-afk"}
```

Wayland idle detection is platform-limited by the underlying crate; that constraint must be documented in packaging rather than hidden.

### `aw-app`

Native Rune dashboard. It embeds `aw-server` and `aw-store` by default, or connects to an external server with `--server`. Its first surface answers the daily questions ActivityWatch users actually open the dashboard for:

- How much active time today?
- How much AFK time?
- Which applications consumed time?
- What happened most recently?

The app uses `rune::Latest` for network reads, keeping blocking HTTP off the UI thread. Visual design follows a restrained native dashboard language: quiet neutral surfaces, compact typography, small status indicators, accent color reserved for data and focus.

## Contract decisions

### Event duration wire shape

Events serialize duration as fractional seconds for compatibility. Internally the store converts timestamps and end times to integer nanoseconds. This boundary must be tested because precision drift here corrupts all downstream analytics.

### Heartbeats

Heartbeat merging is a semantic contract, not a storage optimization. Events merge only when:

- data is unchanged
- heartbeat ordering is valid
- the new heartbeat starts within the configured pulse window

The row id is preserved when merged so clients see one evolving event rather than fragments.

### Time range reads

Queries use overlap semantics and clip event duration to the requested time range. This is subtle upstream behavior and remains hidden inside `aw-store`.

### Bucket ids

Bucket names remain compatible with upstream conventions such as `aw-watcher-window_<hostname>`. `!local` is resolved server-side into the real hostname and a generated device id.

## Migration phases

### Phase 0: semantic reference and playbook, complete

- Map ActivityWatch upstream architecture.
- Identify the existing upstream Rust implementation as a semantic reference.
- Distill migration lessons from Zed, Discord, Dropbox, and Figma.
- Establish Rune revision pinning and headless verification patterns.

### Phase 1: vertical capture slice, current

- Rust workspace.
- Core models and heartbeat semantics.
- SQLite store.
- Local REST server.
- Blocking client.
- Window and AFK watcher binaries.
- Rune dashboard shell.
- Documentation and local validation.

### Phase 2: honest data compatibility

- Import upstream exports.
- Export full buckets.
- Compare event counts and durations against upstream over fixed fixtures.
- Implement or explicitly subset the ActivityWatch query language.
- Add canonical fixtures and deterministic randomized heartbeat/store tests.

### Phase 3: watcher coverage

- Browser watcher bridge or native messaging host.
- Editor watcher integrations.
- Platform packaging and launch agents.
- Permission onboarding for macOS accessibility/screen recording and Wayland/X11 differences.

### Phase 4: dashboard parity and native excellence

- Timeline visualization.
- Activity, bucket, and query explorer surfaces.
- Search/filter and date navigation.
- Category/color rules.
- Native menus, shortcuts, tray/menu-bar integration.
- Headless Rune snapshot coverage for each surface.

### Phase 5: measured replacement decision

Measure before calling the rewrite a replacement:

- idle memory
- CPU use while watchers run
- heartbeat insert throughput
- range query latency over realistic data volume
- cold start
- UI frame behavior
- database size growth

Upstream implementation remains the reference baseline. The rewrite is successful only if it preserves contracts and wins or materially improves at least one product-relevant dimension without unacceptable regression elsewhere.

## Key risks

1. **Scope illusion:** ActivityWatch looks small but its ecosystem includes many watchers, transforms, exports, categories, and platform packaging details.
2. **Query language parity:** implementing a subtly wrong interpreter is worse than explicit `501` responses.
3. **Platform capture differences:** active-window and idle APIs vary sharply across macOS, Windows, X11, and Wayland.
4. **Timeline correctness:** nanosecond conversion, overlap clipping, heartbeat coalescing, and timezone display errors are easy to miss.
5. **Rust compile graph:** Rune is large. Keeping core crates independent is essential for developer iteration.
6. **Privacy:** activity data is sensitive. Localhost binding is not enough for final release; final packaging needs explicit local access controls and careful logging.

## Verification seams

These seams are pre-agreed for tests in this scaffold:

- `aw_core::merge_heartbeat` and serde wire forms.
- `Store` public methods using in-memory SQLite.
- REST API through `aw_client` against a spawned localhost server.
- Watcher event construction and heartbeat cadence as pure/injectable logic where practical.
- Rune scene rendering and element-tree output once fixture scenes are added.

Tests should not inspect SQLite rows when a public behavior assertion suffices. Schema-specific tests belong only to migration behavior.
