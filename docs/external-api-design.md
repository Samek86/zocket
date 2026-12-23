# Zocket.Chat external API and hooks design (2026-12-22)

Status: implemented and released (local REST + SSE, settings UI, token/scopes,
audit log, `GET /v1/unread`, stdio MCP adapter `--mcp` since v0.1.3);
webhooks remain phase 2.

Goal: let local external systems (scripts, home automation, other agents,
monitoring) send a message to a channel or person, fetch past messages, and
receive new-message events, without changing the Rocket.Chat server
(0.74.3) and without exposing the user's credentials.

## Recommendation in one line

Ship a **localhost-only REST API + Server-Sent Events (SSE)** in the app,
off by default, guarded by a per-install token with scopes; add **outgoing
webhooks (HMAC-signed)** as phase 2 for systems that cannot hold a
connection; skip WebSocket unless a real consumer needs bidirectional
streaming. REST+SSE is the easiest thing to integrate from curl, Python,
PowerShell, Node, and browsers, and SSE auto-reconnects with a built-in
last-event-id resume that WebSocket would have to reinvent.

## Why not just use the Rocket.Chat API directly?

Rocket.Chat already has most of this, and external systems that can hold
server credentials should prefer it:

| Need | Rocket.Chat native | Limitation on this server |
|---|---|---|
| Send | `POST /api/v1/chat.postMessage`, incoming webhook integrations | Needs a personal access token or admin-created integration; posts as that user/bot |
| DM a person | `im.create` then `chat.postMessage` | Same token requirement |
| History | `channels.history` / `groups.history` / `im.history`, `chat.search` | Token must belong to a joined user |
| New messages | Outgoing webhook integrations, or DDP `stream-room-messages` subscription | Outgoing webhooks are admin-configured per room/trigger; DDP is Meteor-specific and awkward outside JS |
| Bots | Bot users + integrations | Requires server admin cooperation |

The gap zocket fills: the user is already logged in on their PC, the
server is old (0.74.3) and not theirs to reconfigure, and local tools
should not each hold a server token. A local API reuses the app's session,
inherits exactly the rooms the user can see, and works with zero server
changes. The trade-off is availability: it only works while the app is
running (same constraint as scheduled send), and it acts **as the user**,
so its security design matters more than its feature list.

Rule of thumb to document for users: server-side, always-on automation
belongs on Rocket.Chat integrations/bots; local, personal automation
belongs on the zocket API.

## Transport comparison

| Option | Pros | Cons | Verdict |
|---|---|---|---|
| REST (HTTP/JSON) | Universal, curl-testable, request/response fits send+history | No push | **Phase 1, core** |
| SSE (`text/event-stream`) | One-way push over plain HTTP, auto-reconnect, `Last-Event-ID` resume, trivial clients | One-way only (fine here), some proxies buffer (localhost: no proxy) | **Phase 1, events** |
| Outgoing webhook | Receiver needs no persistent connection; fits existing webhook ecosystems | Receiver must run an HTTP server; retries/signing/queueing on us | **Phase 2** |
| WebSocket | Bidirectional, low overhead | Client complexity, reconnect/resume hand-rolled, overkill for one-way events | Later, only on demand |
| Named pipe / Unix socket | No port, OS-level ACLs | Windows-only ergonomics, no curl/browser, harder from WSL/containers | Optional CLI transport later |
| MCP server adapter | Agents (Claude etc.) can call tools natively | Narrow audience today | Phase 3, thin wrapper over REST |

## API surface (v1)

Base: `http://127.0.0.1:<port>/v1` — loopback only, never `0.0.0.0`.
Default port fixed (e.g. 9474) with fallback + discovery file (below).

Auth on every request except `/v1/health`:
`Authorization: Bearer <token>`.

### Rooms and people (discovery)

```
GET /v1/rooms                 joined rooms: id, type (channel|group|dm), name, unread
GET /v1/users?query=tanaka    people search for DM targets
```

Everywhere a room is referenced, accept one `room` field resolved in this
order: room id, `#channel-name`, `@username` (DM, created if needed).
This is the single biggest ease-of-integration win: scripts should not
need to look up ids for the common case.

### Send

```
POST /v1/messages
{ "room": "#general", "text": "deploy finished", "idempotency_key": "ci-1234" }
→ 201 { "id": "...", "room_id": "...", "ts": "..." }
```

- `idempotency_key` optional but recommended; same key within 24h returns
  the original message instead of double-sending (retry-safe scripts).
- Optional fields later: `thread_id`, `attachments` (phase 2+).
- Messages sent via API are tagged internally (`source: "api"`) so event
  consumers can ignore their own echoes and avoid reply loops.

### Unread (v0.1.3)

```
GET /v1/unread?limit_per_room=50&room=#general&include_messages=true
→ { "total_unread": 3, "rooms": [ {id,type,name,unread,alert,last_read,
    messages:[...since last_read, oldest first...], returned, truncated} ] }
```

Read scope. Only rooms with unread>0 or alert. Fetching does not mark
anything read. `include_messages=false` returns counts only.

### MCP (v0.1.3)

`ZOCKET_API_TOKEN=<token> Zocket.Chat.exe --mcp` is a stdio MCP server
wrapping this REST API (tools: list_rooms, list_people, get_unread, get_history,
search_messages, send_message). The GUI must be running with the API
enabled; scopes apply unchanged.

### More endpoints (v0.1.3, read scope unless noted)

`GET /v1/me`, `GET /v1/rooms/{room}` (+`/members` `/files` `/pinned`
`/starred` `/mentions`), `GET /v1/download?url=/file-upload/...`
(same-server paths only, 10MB cap, base64). Send scope:
`POST /v1/messages/{id}/react|edit|delete|pin|unpin|star|unstar`
(server enforces own-message/permission rules), `POST /v1/rooms/{room}/read`
(explicit; unread fetch never marks read) `/unread` `/typing` `/upload`
(base64, 25MB cap), `POST /v1/presence`, `POST /v1/dm`.
Threads/replies do not exist on Rocket.Chat 0.74.3 (no tmid), so no
thread API. MCP tools mirror these.

### History and search

```
GET /v1/rooms/{room}/messages?limit=50&before=<cursor>
GET /v1/search?q=お疲れ様です&room=#general&limit=50
→ { "messages": [ {id, room_id, room_name, sender, text, ts, edited, thread_id} ],
    "next_cursor": "..." }
```

- Cursor = opaque (timestamp+id), newest-first, stable under new arrivals.
- Backed by the same server calls the UI uses (`chat.search`, history
  endpoints); no local scraping of the message list.
- Plain-text `text` plus optional `raw` (original markdown) field.

### Events (SSE)

```
GET /v1/events?rooms=#general,@tanaka&types=message.created
Accept: text/event-stream

id: 1042
event: message.created
data: {"id":"...","room_id":"...","room_name":"general","sender":"yamada",
       "text":"...","ts":"...","mentions_me":true,"source":"user"}
```

- Event types v1: `message.created`, `message.edited`,
  `message.deleted`, `mention` (subset flag is enough; keep one stream),
  `connection.state` (server connected/disconnected, so consumers know
  why events paused).
- Filters: rooms, sender, mention-only, keyword contains. Filtering
  server-side (in-app) keeps chatty rooms off the wire.
- Resume: ring buffer of recent events (e.g. last 1000 / 1 hour);
  reconnect with `Last-Event-ID` replays the gap, else sends
  `event: resync` telling the client to refetch history. This is what
  makes SSE reliable enough to build on.
- Heartbeat comment line every 25s so dead connections are detected.

### Webhooks (phase 2)

Settings UI registers `{url, rooms, types, secret}`. Delivery:
`POST` JSON same payload as SSE, headers
`X-Zocket-Event`, `X-Zocket-Delivery` (uuid), and
`X-Zocket-Signature: sha256=<HMAC(secret, body)>`.
Retry with backoff (1m, 5m, 30m, 2h; then drop + log), persisted queue so
an app restart does not lose deliveries, per-webhook enable/disable and
last-delivery status in settings. SSRF guard: block link-local/metadata
addresses, require explicit opt-in for non-loopback LAN targets, never
follow redirects to a different host with the signature attached.

## Security design (the important part)

This API can impersonate the user in chat. Treat it like a credential.

1. **Off by default.** Enabled in settings (Japanese UI) with a plain
   warning of what it allows. Enabling generates the token.
2. **Loopback only**, bind `127.0.0.1`. No LAN exposure option in v1;
   remote access, if ever, goes through the user's own tunnel (Tailscale)
   at their risk, documented as such.
3. **Token**: 256-bit random, shown once in settings with copy button,
   stored DPAPI-sealed like resume tokens, rotatable/revocable in one
   click. Constant-time comparison. Never logged.
4. **Scopes per token** (multiple named tokens allowed, one per tool):
   `read` (rooms/history/search), `send`, `events`. Default new token:
   `read`+`events`; `send` must be ticked explicitly. No admin scope,
   ever.
5. **Optional send confirmation**: per-token "ask before sending" toggle;
   API send then pops a small in-app confirm (sender tool name, room,
   text) with approve/deny. Default off for `send`-scoped tokens the user
   created deliberately, recommended on in the UI copy. (Decide default
   with user feedback; mechanism is cheap.)
6. **Browser/DNS-rebinding defense**: reject requests whose `Host` is not
   loopback, no CORS headers (browsers cannot read responses), require
   the bearer token (a random website cannot guess it, and cannot set
   the header cross-origin without a preflight we never approve).
7. **Rate limits**: e.g. send 30/min/token, read 120/min, events
   connections 8/token. Protects the server and catches runaway loops.
8. **Audit log**: settings page lists recent API activity (time, token
   name, action, room) — no message bodies. Makes misuse visible.
9. **Loop prevention**: `source:"api"` on own sends, consumers can filter
   `exclude_source=api`; webhook deliveries never trigger other webhooks.
10. **Discovery**: `%APPDATA%\Zocket.Chat\api.json` (port, version, pid)
    written while enabled, removed on exit, so local tools find the API
    without port guessing. Token is **not** in this file.

## Implementation sketch (fits current architecture)

- HTTP server on the job pool / its own thread (tiny_http or axum on the
  existing tokio runtime; decide by binary-size measurement). UI thread
  never touches it; sends go through the same session command path as the
  composer, reads reuse protocol crate calls.
- Event bus: DDP session already receives room message streams; publish
  normalized events to a broadcast channel with the ring buffer; SSE and
  webhook delivery both subscribe. One normalization point, two transports.
- Backpressure: bounded per-subscriber queue; slow SSE consumer gets
  `resync` + disconnect rather than unbounded memory (memory budget is a
  product feature here).
- Settings UI: new "外部API" section — enable toggle, token list
  (name/scopes/rotate/revoke), webhook list (phase 2), audit log,
  copy-paste curl examples. Muse makes the design sample first per
  standing rule.
- CLI helper later: `zocketctl send --room '#general' 'text'` reading
  `api.json` + token from env, for shell scripts that dislike curl+JSON.
- MCP adapter later: stdio MCP server exposing `send_message`,
  `search_messages`, `list_rooms` tools over the same REST core.

## Phasing

1. **MVP**: settings toggle + token/scopes, `GET /v1/rooms`,
   `POST /v1/messages` (idempotency), history, search, SSE events with
   filters + resume, audit log, curl examples in settings and README.
2. **Webhooks**: registration UI, HMAC, persisted retry queue, delivery log.
3. **Adapters**: `zocketctl` CLI, MCP server, thread replies/attachments
   in send, reaction/typing events if consumers ask.

## Open questions for the user

- Send-confirmation default: silent (automation-friendly) or ask
  (safer)? Per-token toggle either way.
- Fixed port vs random+discovery file only? Fixed is easier for scripts
  on other machines via tunnel; discovery file covers local tools.
- Is LAN/Tailscale access wanted at all, or loopback-only forever?
- Which first consumer: shell scripts, home automation, an agent (MCP),
  or monitoring alerts? That decides whether webhooks or MCP is phase 2.
