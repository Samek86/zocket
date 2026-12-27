# Third-party notices

## Image editor (enquadre)

The image paste editor's window layout, tool set and editing behavior are
modeled on [Microck/enquadre](https://github.com/Microck/enquadre)
(commit `69a8287`, GNU Affero General Public License v3.0), whose editor
layout was in turn inspired by edit.here (MIT, Copyright (c) 2026
OpenCore). The zocket editor is an original implementation written for
this project in Rust + Slint: no enquadre source code, icons, fonts or
other assets are copied or included. Only the editing part is modeled;
enquadre's screenshot capture, tray app, OCR engines (PaddleOCR),
updater and settings are not included. OCR in zocket uses the Windows
system OCR API. Zocket.Chat itself is licensed under AGPL-3.0 (see
LICENSE), so enquadre code may be incorporated directly in the future
provided its AGPL-3.0 obligations and notices are preserved.

## Slint

The UI is built with [Slint](https://slint.dev) under its royalty-free
license; the About screen shows the required AboutSlint widget.

## Rocket.Chat icons

Bundled Rocket.Chat 0.74.3 icon artwork keeps its original license; see
`crates/zocket-ui/icons/LICENSE-rocketchat.txt`.
