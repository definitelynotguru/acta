> Status: superseded in current Rune `dev` by `El::native_view` on macOS, iOS, Windows, and the web. The remaining Linux gap is filed as [anomalyco/rune#6479](https://github.com/anomalyco/rune/issues/6479). This is the historical pinned-revision draft.

# Issue: no public embedded webview/HTML surface

## Summary

Rune does not expose a public embedded webview, iframe, or HTML-hosting element that a native desktop app can place in its element tree. The only iframe references in the checked Rune revision are internal hidden print frames in the web platform implementation, not an app-facing surface.

## Evidence

Rune revision: `76271df103869e47017b6a0a32879c745e18b0ff`

A search of `crates/rune/src` and `crates/rune-kit-core/src` finds no public `WebView`, iframe element, or equivalent embedded HTML API. The only iframe implementation is internal to `crates/rune/src/platform/web/platform.js` for hidden printing:

```js
const iframe = document.createElement('iframe');
iframe.setAttribute('aria-hidden', 'true');
iframe.setAttribute('data-rune-print', '1');
```

That implementation is not exposed to native desktop applications and is not a general web-content surface.

## Expected

Compile-fail reproduction: `docs/rune-issues/repros/embedded-webview-surface` in the Acta repository. It uses the desired `rune::web_view()` shape and fails at the pinned revision because no such public API exists.

A desktop embedding API conceptually like:

```rust
web_view()
    .w_full()
    .h(480.0)
    .url("http://127.0.0.1:5600/pages/custom/?hostname=host")
```

with enough lifecycle control for an app to load a same-origin or localhost URL inside a native element. Navigation, script execution, and remote-content policy can remain explicit configuration; the missing primitive is the embeddable surface itself.

## Actual

A Rune application can open a URL in the external browser, but cannot host that page in-place inside the native UI.

## Impact in ActivityWatch-Rune

ActivityWatch's Activity custom views support `custom_vis` elements. Upstream renders these as in-place iframe visualizations served by aw-server at URLs shaped like:

```text
/pages/{visname}/?hostname={host}&start={start}&end={end}&title={title}
```

The Rust+Rune port can construct the exact URL and provide an external-browser fallback, but cannot match the upstream in-place behavior. The fallback is visible in `crates/aw-app/src/pages/activity/` as `Open custom visualization in browser` rather than an embedded visualization.

## Workaround used

Open the generated custom-visualization URL in the system browser. This preserves access to the visualization but not upstream layout, sizing, or in-page continuity.
