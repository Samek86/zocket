# Image editor study: mark-shot / screenit / Snapt vs zocket

Date: 2026-12-21. Scope: zocket's image-paste pre-send editor (separate
window, vector objects, send to the open room). The three reference
projects are screenshot tools; capture/pin/OCR/recording features are
out of scope for a chat paste editor and are listed only to mark them
rejected.

## Sources and licenses (verified from repository pages, 2026-12-21)

| Project | Repo | License | Notes |
| --- | --- | --- | --- |
| mark-shot | github.com/jswysnemc/mark-shot | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`) | Rust, own software-drawn UI, Linux/Windows/macOS |
| screenit (screenIt) | github.com/Busbar2297/screenit | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, `ATTRIBUTION.md`) | Rust + egui, Windows, headless tested engine |
| Snapt | github.com/vkardin/snapt | MIT (`LICENSE`) | Rust, Windows/macOS/Linux, LightShot-style |

**Reuse decision: no source code was copied from any of them.** The
zocket editor is an original implementation (Slint window + SVG model
rendered with resvg, objects in image coordinates). Only feature ideas
and interaction conventions (tool set, keyboard shortcuts) were adopted,
which are not copyrightable expression. Therefore no Apache/MIT
attribution notice is required in the source. If code is ever ported
later, add the corresponding license text and attribution first.
GPL-licensed screenshot tools that surfaced in search were not used.

## Feature matrix

Legend: ● present, ○ absent, ◐ partial. "zocket before" = first editor
iteration; "zocket now" = after this study.

| Feature | mark-shot | screenit | Snapt | zocket before | zocket now | Decision |
| --- | --- | --- | --- | --- | --- | --- |
| Pen (freehand) | ● | ● | ● | ● | ● | keep |
| Highlighter/marker (translucent) | ● | ● | ● | ○ | ● | **adopted** (H) |
| Straight line | ● | ● | ● | ○ | ● | **adopted** (L), Shift = 45° snap |
| Arrow | ● configurable head | ● | ● | ● | ● | keep, Shift snap |
| Rectangle | ● corner-radius handle | ● | ● | ● | ● | keep; radius handle rejected (low value in chat) |
| Ellipse | ● | ● | ● | ● | ● | keep |
| Filled rect/ellipse toggle | ◐ | ◐ | ● (F) | ○ | ● | **adopted** (F, 30% fill so content stays visible) |
| Text | ● | ● | ● | ● | ● | keep, double-click re-edit, Japanese via system fonts |
| Callouts | ○ | ● | ○ | ○ | ○ | rejected: text + arrow covers chat use |
| Numbered steps | ● | ● | ● | ○ | ● | **adopted** (N), auto-increment, duplicate renumbers |
| Blur / pixelate redact | ● redact filters | ● blur + Smart Redact | ● pixelate + blur | ○ | ● mosaic | **adopted** (B): non-destructive pixelate region, movable until send; preview base re-rendered so shown = sent. Smart/auto redact rejected (OCR dependency) |
| Spotlight (dim rest) | ○ | ● effect | ● | ○ | ○ | rejected: crop + arrow covers it; dimming hurts chat readability |
| Shape markers / stamps (24) | ● | ● stamps | ○ | ○ | ○ | rejected: bloat for paste-and-send |
| Eyedropper | ● | ○ | ● | ○ | ○ | rejected for now: fixed palette is faster; revisit if asked |
| Magnifier / ruler / laser | ● | ● magnifier | ● magnifier | ○ | ○ | rejected: capture-precision tools, not paste annotation |
| Crop (drawings preserved) | ◐ region re-select | ● crop + cut-out | ● | ● | ● | keep, undoable, dimmed outside |
| Select / move / resize | ● + rotate, multi-select | ● editable until export | ● move/delete | ● corner resize | ● | keep; rotate/multi-select rejected (complexity vs chat use) |
| Duplicate object | ◐ | ◐ | ○ | ○ | ● | **adopted** Ctrl+D |
| Z-order front/back | ◐ | ◐ | ○ | ○ | ● | **adopted** PgUp/PgDn |
| Undo/redo | ● | ● unlimited | ● | ● cap 100 | ● cap 100 | keep |
| Keyboard tool shortcuts | ● configurable | ● V/A/L/R/E/T/S/H/B/P/C | ● P/L/A/R/E/M/T/N/B/U/H/C | ○ | ● V/P/L/A/R/E/H/N/B/T/C/F | **adopted**, aligned with screenit/Snapt conventions |
| Shift constrain (square, 45°) | ◐ | ◐ | ● | ○ | ● | **adopted** |
| Per-tool color/width memory | ● | ◐ | ◐ | ○ | ● | **adopted** |
| Canvas zoom/pan | ● | ● Ctrl+wheel, fit/100% | ◐ pin zoom | ○ fit only | ○ fit only | deferred: fit-to-window covers paste sizes; zoom adds pan state risk. Revisit for large screenshots |
| Export frame padding/shadow, effects | ● | ● borders/shadow/etc | ○ | ○ | ○ | rejected: chat image should stay plain |
| Copy/save/print/pin/OCR/translate | ● | ● | ● | ○ send only | ○ send only | rejected: zocket sends to room; OS tools cover the rest |
| Capture (region/window/scroll/record) | ● | ● | ● | ○ | ○ | out of scope: image arrives via clipboard paste |

## zocket-specific advantages kept

- **Preview = sent image.** One vector model; preview overlay and final
  PNG render from the same SVG; mosaic is applied to pixels in both
  preview base and final render. Reference tools export from a raster
  canvas where preview/export can drift.
- **Non-destructive everything until send**, including crop and mosaic
  (regions move/resize, undo restores original pixels). Snapt/screenit
  keep objects editable too; blur there is typically baked earlier.
- **Room-aware send**: renders PNG and uploads to the room open at paste
  time through the existing upload policy/progress path.
- **Performance guards**: overlay preview rendered at display scale
  (long edge cap 1600) while final PNG is full resolution; system font
  database cached once instead of reloaded per paint.

## Known limits / unverified

- No zoom/pan yet; very large images are fit-scaled only.
- Text is single-line; selection box width is estimated (glyphs are
  laid out by the SVG renderer).
- Only clipboard paste opens the editor; file-picker/dropped images
  still use the old preview flow.
- Live capture verification on the home PC is still pending (see GOAL).
