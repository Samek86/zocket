# Zocket.Chat performance plan (2026-12-21)

Goal: very fast responsiveness. Most work off the UI thread; UI thread only
applies ready-made results. Multithreading is a means, not the goal: a single
blocking call on the UI thread (test-31 role badges, 804ms of 922ms room-open)
hurts more than any missing parallelism.

## Current state (main ff58f95 audit)

- UI: Slint event loop, `main.rs` ~19.7k lines, `view.rs` ~8.2k, `flow.rs`
  ~2.5k. State is `Rc<RefCell<...>>` on the UI thread; background results come
  back via `slint::invoke_from_event_loop` and repeated `Timer` polls
  (several 60-500ms timers).
- Network: `reqwest::blocking` clients; DDP session on its own thread with
  tokio runtime (`client.rs` spawn_session); WebRTC on its own runtime.
- Ad-hoc `std::thread::spawn` in ~15 places (avatars/images/search/update/
  scheduled send etc.), no shared pool, no priorities, no cancellation
  discipline beyond session commands.
- Message rows: fingerprint cache + diff apply (test-16); flex lists still
  rebuild wholesale. Layout (flow/markdown/KaTeX/emoji) runs on UI thread.
- Image/avatar decode+scale on background threads, caps in place
  (avatars 512, images 384, emoji bands 2).
- Known wins already: lazy i18n, emoji bands, thin LTO, async role badges.

## Targets (measure before/after each phase, dev server + home PC)

| Metric | Target |
|---|---|
| Room open to first paint (cached) | < 50ms |
| Room open to first paint (network) | < 150ms after history response |
| Scroll frame time p95 | < 16ms (60fps), no frame > 50ms |
| Keypress to composer paint | < 16ms |
| Send click to optimistic row | < 50ms |
| Global search first results | < 300ms, streamed per room |
| Startup to window | < 500ms, to last room < 1s |
| UI thread block > 50ms | zero in normal use (instrumented) |

## Phase 0: instrumentation (prerequisite, small)

- Frame/block watchdog: log any UI callback > 16ms with name (debug flag
  `ZOCKET_PERF=1`), room-open timeline marks (click, history, layout, paint).
- Repeatable bench: `--bench` scenarios room-open/scroll/search on dev server
  seeded large room (1000+ messages, 50 senders, images/code/links).
- Every later phase reports these numbers; no phase merges on vibes.

## Phase 1: UI thread never blocks (biggest win)

- Audit every synchronous `session.*` / blocking reqwest call reachable from
  UI callbacks; move behind a single **job system**: bounded thread pool
  (e.g. 4 workers: network, decode, layout, misc), priority queue
  (interactive > visible > background), cancellation tokens per room/screen
  so stale work dies on switch.
- Replace timer polling with channel + `invoke_from_event_loop` wakeups;
  coalesce repaints (dirty flags, one paint per frame).
- Optimistic send already; extend optimistic pin/react/edit/delete.
- Risk: ordering bugs. Mitigate with sequence numbers per room and tests.

## Phase 2: parallel layout and rendering prep

- Move flow layout/markdown/KaTeX shaping for off-screen rows to pool;
  UI thread layouts only visible rows synchronously, rest streams in.
  (parley/fontique collection is Mutex-guarded; verify Send/Sync or
  per-worker collections.)
- Virtualize message list fully: only visible ± buffer delegates exist;
  row heights cached by fingerprint+width.
- Flex lists get the same fingerprint diff as message rows.
- Emoji/image decode pool with priority = on-screen first; prefetch
  avatars for sidebar, next-room history on hover.
- Risk: text measurement drift between threads (selection saga). Keep one
  measurement code path, golden tests at multiple DPI.

## Phase 3: network parallelism

- Global search: per-room `chat.search` already parallelizable; cap
  concurrency (e.g. 8), stream results as rooms answer, cancel on new query.
- History: fetch latest 50 first paint, older pages in background;
  role badges/members/avatars batched + cached with TTL (test-31 lesson:
  never N sequential calls; batch or parallel with cap).
- Connection reuse/keep-alive check, HTTP/2 where server allows,
  compression. DDP reconnect backoff + resubscribe batching.
- Local cache: persist last rooms/messages to disk (encrypted like tokens)
  for instant startup paint, then reconcile. Biggest perceived-speed win
  after Phase 1. Risk: staleness/privacy; cap size, clear on logout.

## Phase 4: startup and memory

- Lazy-init: WebRTC, livechat, admin, KaTeX fonts, emoji bands on first use
  (partly done); defer update check/scheduled scan past first paint.
- Profile allocator again with real workload (mimalloc lost at login screen;
  retest under scroll/search), trim caches by memory pressure.
- Split `main.rs` by domain to cut rebuild time (dev speed, not runtime).

## Non-goals / cautions

- No rayon-everywhere: pool + priorities beat unbounded threads; cap workers
  to cores-1, keep memory ~1/8 of official client.
- No GPU rewrite; femtovg is fine once UI thread stops blocking.
- Each phase ships as its own test-N with bench numbers in release notes.

## Status 2026-12-21 (test-32)
- Phase 0: `ZOCKET_PERF=1` UI-block logging (>16ms, via `guarded`).
- Phase 1: bounded priority job pool (`jobs.rs`, 4-8 workers) behind
  `background()`; update check deferred 5s at Background priority.
- Phase 2 (partial): flex row fingerprint cache; message fingerprint
  hashes JSON without stringifying. Full virtualization/off-screen
  layout not yet done.
- Phase 3 (partial): global search, role badges, avatars parallel cap 8;
  images cap 4. Streaming search results + local disk cache not yet.
- Phase 4 (partial): deferred update check. Allocator/main split not yet.
- Dev-server baseline: sequential chat.search over 12 rooms 317ms
  (PowerShell REST); parallel Rust fan-out ships in test-32, in-app
  timing to be measured with ZOCKET_PERF on the real server.

## Status test-33
- Sealed disk room cache (20 rooms x 50 msgs, DPAPI) instant paint, network reconcile.
- Global search streams partial results per 8-room chunk to UI, generation-guarded.
- Frame/UI-block p95 logging every 120 samples under ZOCKET_PERF.
- Message ListView already virtualizes delegates; row fingerprint cache retained. Full offscreen layout/allocator remeasure remain (allocator previously lost; not reintroduced without win).
