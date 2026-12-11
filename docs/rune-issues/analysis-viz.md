# Rune framework notes: timeline, trends, timespiral, and graph

No verified Rune framework limitation was found while implementing these four pages.

The required visualization behavior was implementable with existing Rune APIs:

- `Shape` supports filled compound paths, strokes, lines, rectangles, and rounded rectangles used by the timeline bars, stacked trends chart, timespiral rings, and graph nodes/links.
- `canvas` plus absolutely positioned `El` children supports mixed vector drawing, labels, hit targets, and focus/press interaction.
- `WheelEvent` includes precise `dx`/`dy` and element-local `x`/`y`, so cursor-anchored timeline zoom and horizontal pan do not require missing pointer data.
- `on_key`, `on_hover_change`, `on_press`, focus metadata, roles, and labels are available for keyboard navigation and event hit targets.
- `Text` rotation is available for the angled timespiral date labels.
- `text_input` is sufficient for the date/time and graph option fields used here.

Remaining differences from the Vue implementation are implementation or data-loading gaps in this port, not verified missing Rune APIs. In particular, the upstream browser libraries provide off-the-shelf timeline virtualization/group expansion, native date/time picker popups, D3 force simulation, and Chart.js axis/tooltip behavior; equivalents have to be built in application code, but their absence as prebuilt widgets is not evidence that Rune cannot express them.
