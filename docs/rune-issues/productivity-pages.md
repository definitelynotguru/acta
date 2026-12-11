# Rune issues encountered while porting the productivity pages

No verified Rune framework defects or missing APIs were confirmed in this pass.

Notes on things checked before deciding not to file them as Rune issues:

- `TextEdit` initially appeared not to display programmatically assigned strings, but the documented API is `TextEdit::new(...)` / `replace_text(...)`; direct mutation of `text` is explicitly not the supported replacement path. Using the documented API fixed the page behavior.
- File export is available through `Tx::save_file` / `FileDialogOptions`, so the export buttons are implemented rather than documented as a missing capability.
- Choice controls were composed from focusable/pressable elements. Rune exposes accessibility roles and overlay primitives, so the absence of a prebuilt HTML-like `<select>` widget is a component-composition gap in this port, not a verified framework defect.
