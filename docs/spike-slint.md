# Slint spike

Gate 2 replaces this mock with a replica of the Rocket.Chat 0.74.3 client. The numbers below are the spike window, not the replica.



Slint **1.19.0** (crate `slint`, feature `compat-1-18`). The UI crate is `crates/zocket-ui`. Protocol crates are not in this spike.

The window is a fake chat, light theme by default, with a dark theme toggle. It is a no-frame window with a 36px title bar (drag region and caption buttons). The icon is the Z mark (`crates/zocket-ui/icons/zet-app-256.png`, also `zet.svg`). The Windows exe embeds `icons/zocket.ico`.

Layout, from the left:

- a 56px rail (logo, theme toggle, avatar that opens About)
- a 244px sidebar: workspace name アオイ工業, a search field, and a virtualized room list in sections お気に入り / チャンネル / ダイレクトメッセージ. Rows are left-aligned (`#`, a lock, or an avatar), with the unread pill and the mention `@` pill on the right. The scrollbar sits on the sidebar edge. Clicking a row selects it, loads that room's own fake history, puts the room name and topic in the header, and clears that room's unread and mention badges. Filtering matches the room name.
- a message column that takes the rest of the window. Messages are grouped (avatar and name when the sender changes). The list scrolls to the end when a room opens and when a message is sent while the list is already at the bottom. If the user has scrolled up, a send leaves the scroll position alone. `--check` drives that on xvfb and exits non-zero on failure.
- a composer: attach (focuses the field), emoji (inserts 👍), and a send button. Enter sends. Shift+Enter inserts a newline. Enter while `TextInput.preedit-text` is non-empty is accepted and does not send, so a composition confirm is not also a send.

#開発 is the short mock history, including a message with explicit newlines. #雑談 is 300 grouped Japanese lines and is what `--bench` opens. Other rooms have a short history of their own.

About opens a panel with the `AboutSlint` widget.

The font is Noto Sans JP (variable, SIL Open Font License), imported from `crates/zocket-ui/fonts/NotoSansJP-VF.ttf`. The license is `crates/zocket-ui/fonts/OFL.txt`. `default-font-family` is `"Noto Sans JP"`.

## Icons

Every icon comes from the Rocket.Chat 0.74.3 sprite, vendored byte-for-byte as `crates/zocket-ui/icons/rocketchat-0.74.3-icons.svg` (`packages/rocketchat-ui-master/public/icons.svg` at tag `0.74.3`, commit `202a465f`, MIT, license next to it). `build.rs` parses each `<symbol>` with usvg and generates `icons.slint` in `OUT_DIR`: an `Icon { name; tint; }` component whose layers are Slint `Path` elements. Paths that paint `currentColor` take `tint`; the few fixed colors in the sprite stay fixed. The symbol is aspect-fit and centered in the element box and clipped to it, like `.rc-icon`.

Icons are vector paths, so nothing is read from disk, no SVG is decoded at runtime, and no texture is involved. The earlier build drew hand-copied FontAwesome SVGs through `Image` + `colorize`. On FemtoVG, `colorize` renders each image into an offscreen texture (`itemrenderer.rs`, `colorize_image`). That is the only part of the earlier window that needed render-to-texture, and it is the part that was invisible on the owner's Windows machine. Under Wine with Mesa the old exe drew its icons, so the driver-specific failure could not be reproduced here. `Path` uses the same fill pipeline as rounded rectangles, which did render.

Checks:

- `cargo test -p zocket-ui icons` checks that the sprite yields 117 icons (119 symbols, `sort` and `team` are defined twice), that every icon name written in the UI or protocol sources exists, and that every icon drawn by the Slint software renderer is within 2% mean pixel difference of resvg drawing the same symbol at 48 px.
- `zocket-ui --render-icons DIR` draws every icon at 64 px with the software renderer and writes `DIR/<name>.png`. It exits non-zero if an icon that should show ink is blank. Seven symbols are white-only or drawn outside their viewBox in the sprite (`checkmark-circled`, `cross-circled`, `file-document`, `file-generic`, `file-pdf`, `file-sheets`, `folder`); a browser shows nothing on white for those either.

## Text selection

A message body is a read-only `TextInput` with `wrap: word-wrap` and no fixed height, so a drag selects the wrapped lines of that one message and Ctrl+C copies them. The input has to be as tall as the wrapped text. An earlier `height: max(preferred-height, 20px)` collapsed the hit target to one line, which is why a drag copied only the first line.

Selecting across messages by dragging from one into the next does not work in Slint 1.19. Each message is its own text item. The pointer grab stays on the item that received the press, and there is no document-level selection that spans items. `Text` has no selection. `StyledText` can select, but it is still one item, and its text is a styled-text value rather than a plain string shared with the next row.

The fallback is a context menu on each message:

- **Copy message** copies that message as `sender time` plus a newline plus the body (newlines in the body are kept).
- **Copy all text** copies the open room. Each message is the sender line (when the group starts) and the body, separated by newlines.

Both menu actions go through `arboard` onto the system clipboard. A mouse-release selection in the text field is the X11 primary selection; Ctrl+C on the focused field uses the clipboard. `copy_message` and `copy_transcript` are unit-tested. The menu items themselves are not clicked from the Linux check.

Options if a later gate needs a real cross-message drag:

1. Stay on Slint and keep the context menu. This is what the spike does.
2. Render the visible range as one `TextInput` (or one `StyledText`) so the selection is a single string. Virtualization and per-message layout (avatars, grouping, reactions) get harder, because the list is no longer one item per message.
3. Leave Slint for a toolkit whose text view owns the selection. That gives up the IME result this spike was chosen for.

## Build

```bash
cargo test -p zocket-ui
cargo clippy -p zocket-ui --all-targets -- -D warnings
cargo build -p zocket-ui --release
cargo build -p zocket-ui --release --features skia
```

The default release links FemtoVG and the software renderer. `--features skia` also links Skia. On this machine the Skia link needed `libstdc++` on the linker path (`g++`, `libstdc++.so` visible to `rust-lld`).

Run it:

```bash
./target/release/zocket-ui
./target/release/zocket-ui --size 1024x700
./target/release/zocket-ui --dark
./target/debug/zocket-ui --check
SLINT_BACKEND=winit-femtovg ./target/release/zocket-ui --bench
SLINT_BACKEND=winit-software ./target/release/zocket-ui --bench
SLINT_BACKEND=winit-skia ./target/release/zocket-ui --bench
```

`--bench` prints RSS and private bytes at the top of #雑談, scrolls to the end, prints again, and exits. FemtoVG and Skia use `Window::set_rendering_notifier` (`AfterRendering`). The software renderer returns `Unsupported` for that notifier, so its times are from a 50 ms timer after the event loop starts, not from a frame callback. The idle sample is taken after `scroll-to-top`, because opening the room scrolls to the end on its own.

Windows, from Linux, with the MinGW toolchain (no Skia in this build):

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo build -p zocket-ui --release --target x86_64-pc-windows-gnu
```

`build.rs` calls `winres` only when `TARGET` contains `windows` (`cfg(windows)` is the host, so it is false while cross-compiling). It points `windres` and `ar` at `x86_64-w64-mingw32-windres` and `x86_64-w64-mingw32-ar`, then links `resource.o` directly. The MinGW linker otherwise drops `libresource.a` and the exe has no icon.

The exe is `target/x86_64-pc-windows-gnu/release/zocket-ui.exe`. It is a GUI subsystem binary, so it does not open a console. A stripped copy of the exe built here is attached to the pull request (`zocket-ui-windows-x86_64.exe`, 32,356,352 bytes, `.rsrc` present). This agent cannot publish a GitHub release.

## Linux measurements

Host: Ubuntu 24.04, xvfb 1280×800, one fresh X server per process. The binary is the release build with `--features skia`, after the layout and room-switch work. `--bench` opens #雑談 (300 messages).

| File | Bytes |
| --- | --- |
| `target/release/zocket-ui` (femtovg + software + skia) | 48,662,640 |
| same binary, `strip` | 39,275,248 |
| Windows exe, unstripped, no Skia | 40,441,091 |
| Windows exe, `x86_64-w64-mingw32-strip` | 32,356,352 |
| Noto Sans JP variable font | 9,590,732 |

At the top the list reports about 11,647 px (estimated row heights). After the scroll it is 11,333 px at `content-y` −10,690, and `is-at-bottom` is true. RSS does not grow. Private bytes are `Private_Clean` + `Private_Dirty` from `/proc/self/smaps_rollup`. Nothing here was measured on Windows.

### FemtoVG (`SLINT_BACKEND=winit-femtovg`)

First frame is `AfterRendering` frame 1. Idle is frame 8, after a scroll to the top. Scrolled is frame 14.

| Run | First frame | Idle RSS | Idle private | Scrolled RSS | Scrolled private |
| --- | --- | --- | --- | --- | --- |
| 1 | 195 ms | 169,664 KB | 104,672 KB | 169,700 KB | 104,708 KB |
| 2 | 186 ms | 169,976 KB | 105,080 KB | 170,020 KB | 105,124 KB |
| 3 | 199 ms | 169,924 KB | 104,948 KB | 170,040 KB | 105,064 KB |

About 166 MB RSS and 102 MB private. The official client baseline to beat is about 460 MB.

### Software (`SLINT_BACKEND=winit-software`)

Times are timer ticks, not a frame callback. Idle is the third 50 ms tick, at the top. Scrolled is the eighth tick.

| Run | Idle sample | Scrolled sample | Idle RSS | Scrolled RSS | Private |
| --- | --- | --- | --- | --- | --- |
| 1 | 291 ms | 541 ms | 43,212 KB | 43,228 KB | 31,968 → 31,984 KB |
| 2 | 299 ms | 550 ms | 43,024 KB | 43,040 KB | 31,856 → 31,876 KB |
| 3 | 277 ms | 528 ms | 42,656 KB | 42,664 KB | 31,464 → 31,472 KB |

Slint's software-renderer docs still say text is limited to western scripts. In this 1.19 build, with Noto Sans JP embedded, the Japanese sample did render under xvfb. FemtoVG is the renderer to trust for the Windows IME pass.

### Skia (`SLINT_BACKEND=winit-skia`)

Under xvfb, Skia's wgpu surface failed (`Failed to create surface for any enabled backend`) and Slint fell back to the next surface. EGL also warned that DRI3 was missing. The numbers below are that fallback, not a discrete GPU.

| Run | First frame | Idle RSS | Idle private | Scrolled RSS | Scrolled private |
| --- | --- | --- | --- | --- | --- |
| 1 | 177 ms | 169,264 KB | 107,876 KB | 168,380 KB | 106,992 KB |
| 2 | 192 ms | 169,444 KB | 108,140 KB | 168,600 KB | 107,296 KB |
| 3 | 245 ms | 169,104 KB | 107,760 KB | 168,220 KB | 106,876 KB |

`SLINT_BACKEND=winit-skia-software` did not return within 10 minutes under xvfb on the previous binary and was not retried.

## Checks

`cargo test -p zocket-ui` is 12 tests: composer Enter policy, scroll-to-end math, per-room history, unread clearing, sidebar sections and filter, and the copy strings. `cargo clippy -p zocket-ui --all-targets -- -D warnings` is clean.

`zocket-ui --check` under xvfb opens #雑談, checks the header and a cleared unread badge, sends at the bottom, scrolls up and sends again (the position stays), opens #お知らせ, and checks that the copy string for a multi-line message still contains both lines. It printed `CHECK ok`.

Screenshots at 1280×800 (light and dark) and 1024×700 (light) are attached to the pull request. At 1024×700 the sidebar list scrolls; the last direct messages are below the fold, not clipped by a row that cannot scroll. No GitHub Actions.

## Japanese IME checklist (Windows)

The owner already confirmed Japanese IME input on the earlier exe. This rebuild does not change the Enter policy. Run the stripped exe. The composer is focused on startup. Try both **Microsoft IME** and **Google Japanese Input**.

1. Type `nihongo` and convert to 日本語. The preedit should be underlined, and the underline should sit on the composer text, not in a corner of the window.
2. Open the candidate window. It should sit at the caret. Repeat with the composer near the bottom of the screen (this window already places it there) and confirm the candidates stay next to the caret instead of jumping to the top of the display.
3. Start a conversion, then Alt-Tab to another window and back before confirming. The characters in progress should still be there. This is [Slint issue 10861](https://github.com/slint-ui/slint/issues/10861) (the last character was dropped when focus left mid-composition).
4. Press Enter while the preedit is still open. That key should only confirm the conversion. The message list should not gain a row. Press Enter again on the confirmed text and the row should appear, from sender 自分.
5. Press Shift+Enter. The composer should grow a new line and should not send.
6. Insert an emoji from the IME (for example 👍) and send it. The row should show the emoji. Noto Sans JP does not contain color emoji, so this depends on a fallback font.
7. Click a message body and drag. The selection should cover every wrapped line of that message, including a message that contains newline characters (高橋 大輔 in #開発). Ctrl+C copies that message. A drag that starts in one message and moves into the next does not select both. Right-click and use **Copy message** or **Copy all text** for that.
8. Click another room. The row highlights, the header shows that room, the messages change, and its unread badge clears.
