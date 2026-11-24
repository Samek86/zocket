# zocket

zocket is a from-scratch desktop client for an existing Rocket.Chat server. The server stays untouched. The client targets full feature parity with the official clients of that server, using less RAM, starting faster, and carrying fewer bugs than the official desktop app.

## Pinned versions

- Server **0.74.3**, confirmed by `GET /api/info` (`{"version":"0.74.3"}`).
- The official desktop app users run today is **2.17.11**. It loads the web client bundled in server 0.74.3. That web client is the behavior zocket has to match. `docs/parity-audit.md` is the feature-by-feature status (105 done, 55 partial, 112 missing against the 0.74.3 client). `docs/parity-matrix.md` uses those statuses. Protocol calls are in `docs/protocol-0.74.3.md`.

## Architecture

Rust workspace, split so a second messenger could be added later without rewriting the UI:

- A protocol trait is the boundary. Rocket.Chat 0.74.3 is the first implementation.
- REST uses `reqwest` (`/api/v1`, plus the few non-v1 HTTP routes the official client actually needs: avatars and file download).
- Realtime is Meteor DDP over WebSocket, using `tokio-tungstenite` (methods, subscriptions, and the `stream-*` channels).
- A SQLite cache holds rooms, subscriptions, and recent messages so startup does not wait on a full resync.

The UI is **Slint** (latest 1.x, at least 1.19). Among Slint, GPUI, and Iced it has the most stable Japanese IME, the lowest RAM, a stable 1.x API, a built-in tray, and a virtualized ListView. The royalty-free license is fine for this internal app as long as the About screen shows the AboutSlint widget. Japanese IME support is a hard requirement. The RAM number to beat is the official client at about **460 MB**.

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
