# Zocket.Chat

Rust で作り直した、軽くて速い Rocket.Chat クライアントです。Electron を使わず Rust ネイティブ実装で、メモリ使用量は実測で公式クライアント約 580MB に対して約 68MB（約 1/8）です。

Zocket.Chat is a from-scratch Rust + Slint desktop client for an existing Rocket.Chat server (0.74.3). The server stays untouched. No Electron, Tauri, or WebView.

## Features

- Full chat parity with the official 0.74.3 client: rooms, DMs, threads, reactions, files, search, preferences, admin, livechat
- 全チャット横断の統合検索 (global search across all chats, jump to message)
- 予約送信 (scheduled send with missed-send badge; app-local)
- 添付ファイル一覧 (all-rooms attachments: type/room/search filters, thumbnails, Space QuickLook, click jumps to the exact message)
- 外部API (local REST + SSE on 127.0.0.1, off by default, token + scopes; see `docs/external-api-design.md`)
- ファイルサーバー UNC パスのリンク化 (\\server\share paths open the folder in Explorer)
- 画像編集 (paste image editor modeled on enquadre: pen/highlight/arrow/rectangle/text/redact/crop/frame/spotlight/step/color picker, rotate/flip, zoom, copy, paste layer, Windows OCR; see THIRD-PARTY-NOTICES.md)
- Single instance, tray resident, Japanese IME, GitHub-release auto-update
- First launch imports the official client's server and login session

## Pinned versions

- Server **0.74.3**, confirmed by `GET /api/info` (`{"version":"0.74.3"}`).
- The official desktop app users run today is **2.17.11**. It loads the web client bundled in server 0.74.3. That web client is the behavior zocket has to match. `docs/parity-audit.md` is the feature-by-feature status (273 done, 3 blocked on embedded-browser login paths). `docs/parity-matrix.md` uses those statuses. Protocol calls are in `docs/protocol-0.74.3.md`.

## Architecture

Rust workspace, split so a second messenger could be added later without rewriting the UI:

- A protocol trait is the boundary. Rocket.Chat 0.74.3 is the first implementation.
- REST uses `reqwest` (`/api/v1`, plus the few non-v1 HTTP routes the official client actually needs: avatars and file download).
- Realtime is Meteor DDP over WebSocket, using `tokio-tungstenite` (methods, subscriptions, and the `stream-*` channels).

The UI is **Slint** (latest 1.x, at least 1.19). Among Slint, GPUI, and Iced it has the most stable Japanese IME, the lowest RAM, a stable 1.x API, a built-in tray, and a virtualized ListView. The royalty-free license is fine for this internal app as long as the About screen shows the AboutSlint widget. Japanese IME support is a hard requirement. Measured RAM: official client about **580 MB**, Zocket.Chat about **68 MB**.

Tauri, WebView, and WebView2 are explicitly not used.

## Rules

- Electron is not used.
- Tauri, WebView, and WebView2 are explicitly not used.
- The server's own web UI is not embedded.
- No GitHub Actions. Build and test on a local machine.
- Code, comments, and commits stay in English.
- The only credentials in the repo are throwaway local-dev values in `dev/docker-compose.yml`.

## Gates

Gate 1 is the Slint spike: a window with a room list, a virtualized Japanese message list, and a composer, measured for RAM and cold start. Gate 2 drops the custom mock and copies the Rocket.Chat 0.74.3 client: native window frame, the 0.74.3 main screen, login, and a live session against the dev server. Redesign comes after that replica.

The rest of the order is in `docs/parity-matrix.md`: room list, history and realtime, send/edit/delete, unread and mentions, files, search, reactions, notifications and tray, user status, then everything else. The open work, in usability order, is the queue at the top of `docs/parity-audit.md`.

The Slint spike (window, font, measurements, Windows build) is written up in `docs/spike-slint.md`.

## Dev server

Rocket.Chat 0.74.3 and MongoDB 4.0 (replica set) live in `dev/`. From a machine with Docker Compose v2:

```bash
docker compose -f dev/docker-compose.yml up -d
curl -sS http://127.0.0.1:3000/api/info
python3 dev/seed.py
```

The first boot runs Meteor migrations and can take a few minutes before `/api/info` answers. Throwaway admin login, seed data, and shutdown are in `dev/README.md`.

## Protocol inventory

`docs/protocol-0.74.3.md` is generated from a checkout of tag `0.74.3` (not vendored here):

```bash
git clone --depth 1 --branch 0.74.3 https://github.com/RocketChat/Rocket.Chat.git /tmp/Rocket.Chat
python3 tools/extract_protocol_0743.py --source /tmp/Rocket.Chat --out docs/protocol-0.74.3.md
```

Hand-written notes live in `tools/protocol-0.74.3.notes.md` and are spliced in on every run.

## License

Zocket.Chat is free software licensed under the **GNU Affero General
Public License v3.0** (AGPL-3.0). See [LICENSE](LICENSE) for the full
text. The image editor is modeled on
[Microck/enquadre](https://github.com/Microck/enquadre), which is also
AGPL-3.0; see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
