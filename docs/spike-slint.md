# Slint spike

Slint **1.19.0** (crate `slint`, feature `compat-1-18`). The UI crate is `crates/zocket-ui`. Protocol crates are not in this spike.

The window is a fake chat: 30 rooms in the sidebar (unread and mention badges), 300 Japanese messages in a virtualized `ListView` (a header when the sender changes, otherwise just the body), and a multi-line composer. Enter sends and appends a row. Shift+Enter inserts a newline. Enter while `TextInput.preedit-text` is non-empty is accepted and does not send, so a composition confirm is not also a send. Message bodies are read-only `TextInput`s, so the text can be selected and copied. About opens a panel with the `AboutSlint` widget.

The font is Noto Sans JP (variable, SIL Open Font License), imported from `crates/zocket-ui/fonts/NotoSansJP-VF.ttf`. The license is `crates/zocket-ui/fonts/OFL.txt`. `default-font-family` is `"Noto Sans JP"`.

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
SLINT_BACKEND=winit-femtovg ./target/release/zocket-ui --bench
SLINT_BACKEND=winit-software ./target/release/zocket-ui --bench
SLINT_BACKEND=winit-skia ./target/release/zocket-ui --bench
```

`--bench` prints RSS and private bytes, scrolls the list to the end, prints again, and exits. FemtoVG and Skia use `Window::set_rendering_notifier` (`AfterRendering`). The software renderer returns `Unsupported` for that notifier, so its times are from a 50 ms timer after the event loop starts, not from a frame callback.

Windows, from Linux, with the MinGW toolchain (no Skia in this build):

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo build -p zocket-ui --release --target x86_64-pc-windows-gnu
```

The exe is `target/x86_64-pc-windows-gnu/release/zocket-ui.exe`. It is a GUI subsystem binary, so it does not open a console. A stripped copy of the exe built here is attached to the pull request when the host accepts the upload (`zocket-ui-windows-x86_64.exe`, 31,753,216 bytes). This agent cannot publish a GitHub release.

## Linux measurements

Host: Ubuntu 24.04, xvfb 1280×800, one fresh X server per process. The binary is the release build with `--features skia`.

| File | Bytes |
| --- | --- |
| `target/release/zocket-ui` (femtovg + software + skia) | 47,848,344 |
| same binary, `strip` | 38,785,776 |
| Windows exe, unstripped, no Skia | 39,406,579 |
| Windows exe, `x86_64-w64-mingw32-strip` | 31,753,216 |
| Noto Sans JP variable font | 9,590,732 |

The list laid out to about 11,506 px and the bench moved it to `content-y` −10,390 px. After the scroll the reported content height was 10,994 px. That drop is the virtualized list replacing estimated row heights with measured ones. RSS did not grow, which is what virtualization should do for 300 rows.

Private bytes are `Private_Clean` + `Private_Dirty` from `/proc/self/smaps_rollup`. That is the Linux stand-in for a private working set. Nothing here was measured on Windows.

### FemtoVG (`SLINT_BACKEND=winit-femtovg`)

First frame is `AfterRendering` frame 1. Idle is frame 3, still at the top. Scrolled is frame 8.

| Run | First frame | Idle RSS | Idle private | Scrolled RSS | Scrolled private |
| --- | --- | --- | --- | --- | --- |
| 1 | 182 ms | 163,512 KB | 99,252 KB | 162,144 KB | 97,884 KB |
| 2 | 160 ms | 163,632 KB | 99,404 KB | 162,076 KB | 97,848 KB |
| 3 | 159 ms | 163,452 KB | 99,232 KB | 161,888 KB | 97,668 KB |

About 160 MB RSS and 97 MB private, idle or scrolled. The official client baseline to beat is about 460 MB.

### Software (`SLINT_BACKEND=winit-software`)

Times are timer ticks, not a frame callback. Idle is the third 50 ms tick. Scrolled is the seventh.

| Run | Idle sample | Scrolled sample | RSS | Private |
| --- | --- | --- | --- | --- |
| 1 | 178 ms | 379 ms | 39,704 KB | 29,340 KB |
| 2 | 178 ms | 379 ms | 39,636 KB | 29,296 KB |
| 3 | 180 ms | 380 ms | 39,720 KB | 29,380 KB |

RSS did not move after the scroll. Slint's software-renderer docs still say text is limited to western scripts. In this 1.19 build, with Noto Sans JP embedded, the Japanese sample did render under xvfb. FemtoVG is the renderer to trust for the Windows IME pass.

### Skia (`SLINT_BACKEND=winit-skia`)

Under xvfb, Skia's wgpu surface failed (`Failed to create surface for any enabled backend`) and Slint fell back to the next surface. EGL also warned that DRI3 was missing. The numbers below are that fallback, not a discrete GPU.

| Run | First frame | Idle RSS | Idle private | Scrolled RSS | Scrolled private |
| --- | --- | --- | --- | --- | --- |
| 1 | 437 ms | 175,596 KB | 113,912 KB | 175,596 KB | 113,912 KB |
| 2 | 157 ms | 166,188 KB | 104,908 KB | 166,216 KB | 104,936 KB |
| 3 | 158 ms | 166,068 KB | 104,824 KB | 166,076 KB | 104,832 KB |

`SLINT_BACKEND=winit-skia-software` did not return within 10 minutes under xvfb and was killed. It is not in the table.

## Japanese IME checklist (Windows)

Run the stripped exe. The composer is focused on startup. Try both **Microsoft IME** and **Google Japanese Input**.

1. Type `nihongo` and convert to 日本語. The preedit should be underlined, and the underline should sit on the composer text, not in a corner of the window.
2. Open the candidate window. It should sit at the caret. Repeat with the composer near the bottom of the screen (this window already places it there) and confirm the candidates stay next to the caret instead of jumping to the top of the display.
3. Start a conversion, then Alt-Tab to another window and back before confirming. The characters in progress should still be there. This is [Slint issue 10861](https://github.com/slint-ui/slint/issues/10861) (the last character was dropped when focus left mid-composition).
4. Press Enter while the preedit is still open. That key should only confirm the conversion. The message list should not gain a row. Press Enter again on the confirmed text and the row should appear, from sender 自分.
5. Press Shift+Enter. The composer should grow a new line and should not send.
6. Insert an emoji from the IME (for example 👍) and send it. The row should show the emoji. Noto Sans JP does not contain color emoji, so this depends on a fallback font.
7. Click a message body, drag to select, and copy. The body is a read-only text input.
