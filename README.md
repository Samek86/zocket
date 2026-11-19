# zocket

zocket is a from-scratch desktop client for an existing Rocket.Chat server. The server stays untouched. The client targets full feature parity with the official clients of that server, using less RAM, starting faster, and carrying fewer bugs than the official desktop app.

## Pinned versions

- Server **0.74.3**, confirmed by `GET /api/info` (`{"version":"0.74.3"}`).
- The official desktop app users run today is **2.17.11**. It loads the web client bundled in server 0.74.3. That web client is the behavior zocket has to match. See `docs/parity-matrix.md` and `docs/protocol-0.74.3.md`.

## Architecture

Rust workspace, split so a second messenger could be added later without rewriting the UI:

- A protocol trait is the boundary. Rocket.Chat 0.74.3 is the first implementation.
- REST uses `reqwest` (`/api/v1`, plus the few non-v1 HTTP routes the official client actually needs: avatars and file download).
- Realtime is Meteor DDP over WebSocket, using `tokio-tungstenite` (methods, subscriptions, and the `stream-*` channels).
- A SQLite cache holds rooms, subscriptions, and recent messages so startup does not wait on a full resync.

The UI is a fully native Rust GUI. The candidates are **GPUI**, **Slint**, and **Iced**. Gate 1 picks one with a Windows spike that measures RAM, cold start, Japanese IME behavior, and scrolling a 300-message list. Japanese IME support is a hard requirement. The RAM number to beat is the official client at about **460 MB**.

Tauri, WebView, and WebView2 are explicitly not used.

## Rules

- Electron is not used.
- Tauri, WebView, and WebView2 are explicitly not used.
- The server's own web UI is not embedded.
- No GitHub Actions. Build and test on a local machine.
- Code, comments, and commits stay in English.
- The only credentials in the repo are throwaway local-dev values in `dev/docker-compose.yml`.

## Gates

Gate 1 is a native GUI spike: GPUI vs Slint vs Iced on Windows (RAM, cold start, Japanese IME, 300-message list scroll), pick one, then login/session against the dev server.

The rest of the order is in `docs/parity-matrix.md`: room list, history and realtime, send/edit/delete, unread and mentions, files, search, reactions, notifications and tray, user status, then everything else.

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
