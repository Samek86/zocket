# Parity matrix (server 0.74.3)

The "calls" column is what the web client bundled in 0.74.3 actually uses. Desktop 2.17.11 loads that client. Paths are relative to tag `0.74.3`. REST routes exist for many of the same actions and are listed when they are the practical equivalent for a native client; the web client still uses the DDP method.

zocket status is `todo` until a later gate lands the feature. Threads and discussions are `n/a`: they are not in this server.

| Feature | Calls used by the 0.74.3 client | zocket | Gate |
| --- | --- | --- | --- |
| Password login | DDP `login` via `Meteor.loginWithPassword`. Form: `packages/rocketchat-ui-login/client/login/form.js`. REST wrapper `POST /api/v1/login` in `packages/rocketchat-api/server/api.js` (not used by the web form). | partial. REST `login` plus the resume token on the DDP socket. The form is the 0.74.3 card plus a server URL field. | 2 |
| Resume session and logout | Meteor resume token (`{ resume }` on `login`). REST uses the same token as `X-Auth-Token` plus `X-User-Id` (`getUserAuth` in `packages/rocketchat-api/server/api.js`). Logout: DDP `logout`, `POST /api/v1/logout`. | partial. The socket logs in with `{ resume }`. Logout is REST `logout`. The token is not stored on disk. | 2 |
| Japanese IME | Client-side. The server stores UTF-8 message bodies. Usernames default to `^[0-9a-zA-Z-_.]+$` (`UTF8_Names_Validation`). Gate 1 measures IME in the widget spike; sending Japanese text is checked again with send. | todo | 1 |
| Room list (channel, private group, DM) | Methods `subscriptions/get` and `rooms/get` through `CachedCollection` (`packages/rocketchat-models/client/models/CachedChatSubscription.js`, `CachedChatRoom.js`, `packages/rocketchat-ui-cached-collection/client/models/CachedCollection.js`). Server: `server/publications/subscription.js`, `server/publications/room.js`. Live updates: `stream-notify-user` events `subscriptions-changed` and `rooms-changed`. | partial. REST `subscriptions.get` and `rooms.get`, grouped like the 0.74.3 defaults. `stream-notify-user` refreshes the list. | 2 |
| Create channel, private group, or DM | Methods `createChannel`, `createPrivateGroup`, `createDirectMessage` (`packages/rocketchat-lib/server/methods/`). REST wrappers the web client does not call: `channels.create`, `groups.create`, `im.create` / `dm.create`. | partial. The create page calls DDP `createChannel` or `createPrivateGroup` (name, members, readOnly, `{}`, `{ broadcast, encrypted }`) after `roomNameExists`. Invites use the `userAutocomplete` publication. Directory opens a user with `createDirectMessage`. | 2 |
| Join, leave, hide room | `joinRoom`, `leaveRoom`, `hideRoom`, `openRoom`. Sidebar open state is the subscription `open` field from `subscriptions/get`. | partial. Room info calls `hideRoom`, `leaveRoom` and `eraseRoom`. A directory channel the user has not joined is opened with `getRoomByTypeAndName` and `joinRoom`. | 2 |
| Favorite room | `toggleFavorite` (`server/methods/toogleFavorite.js`, client `packages/rocketchat-ui-utils/client/lib/popover.js`). | todo | 2 |
| Discussions | Not in 0.74.3 (no `prid` / discussion parent). | n/a | — |
| Threads | Not in 0.74.3 (no `tmid`). | n/a | — |
| History | `loadHistory` (`packages/rocketchat-ui-utils/client/lib/RoomHistoryManager.js`, `server/methods/loadHistory.js`). Also `loadNextMessages`, `loadSurroundingMessages`, `loadMissedMessages`. REST `channels.history` / `groups.history` / `im.history` wrap the same idea and are unused by the web client. | partial. One page of REST history (80). No load-more. | 2 |
| Realtime messages | `stream-room-messages` subscribed per open room id (`packages/rocketchat-ui-utils/client/lib/RoomManager.js`, server `server/stream/messages.js`). Default cap is 5 open rooms (`rc-maxRoomsOpen`). Server also emits `__my_messages__`; this web client does not subscribe to it. | partial. One `stream-room-messages` subscription for the open room. | 2 |
| Typing indicator | Client write on `stream-notify-room` event `typing` (`packages/rocketchat-ui/client/lib/msgTyping.js`). Allowed by `packages/rocketchat-notifications/server/lib/Notifications.js`. | todo | 3 |
| Send message | `sendMessage` (`packages/rocketchat-ui/client/lib/chatMessages.js`, `packages/rocketchat-lib/server/methods/sendMessage.js`). REST `chat.sendMessage` wraps it and is unused by the web client. Client `ts` must be within 60s of the server. | partial. REST `chat.sendMessage`. The DDP `sendMessage` method is not used. | 2 |
| Edit message | `updateMessage` (`packages/rocketchat-ui/client/lib/chatMessages.js`). REST `chat.update`. | todo | 4 |
| Delete message | `deleteMessage` (`packages/rocketchat-ui/client/lib/chatMessages.js`). Push to other clients: `stream-notify-room` event `deleteMessage` (`packages/rocketchat-lib/server/functions/deleteMessage.js`). Bulk: `deleteMessageBulk`. | todo | 4 |
| Unread counts and mention badges | Fields on the subscription document: `unread`, `userMentions`, `groupMentions`, `alert`, `ls` (`server/publications/subscription.js`). | partial. `subscriptions-changed` applies `unread`, `alert`, `userMentions` and `groupMentions` onto the open list. `hideUnreadStatus` hides the row badge. Opening the focused room calls `readMessages`. | 5 |
| Mark read and mark unread | `readMessages` (`packages/rocketchat-ui-utils/client/lib/readMessages.js`). `unreadMessages` (`packages/rocketchat-message-mark-as-unread/server/unreadMessages.js`, client `popover.js`). | todo | 5 |
| Mentions list | Publication `mentionedMessages` (`packages/rocketchat-mentions-flextab/server/publications/mentionedMessages.js`, client `packages/rocketchat-mentions-flextab/client/views/mentionsFlexTab.js`). | partial. The flex tab subscribes to `mentionedMessages` (rid, 50) and draws the messages. | 5 |
| File and image upload | UploadFS store `Uploads`, then `sendFileMessage` (`packages/rocketchat-file-upload/client/lib/fileUploadHandler.js`, `packages/rocketchat-file-upload/server/methods/sendFileMessage.js`). Cookie `rc_uid` / `rc_token`. REST alternative unused by the web client: `POST /api/v1/rooms.upload/:rid`. | todo | 6 |
| File and image view | `GET /file-upload/:fileId/:name` (`packages/rocketchat-file-upload/server/lib/requests.js`). Message `attachments[].title_link` points here. | todo | 6 |
| Message search | `rocketchatSearch.search` (`packages/rocketchat-search/client/search/search.js`), default provider calls `messageSearch` (`packages/rocketchat-search/server/provider/defaultProvider.js`). REST `chat.search` is unused by the web client. | partial. The search flex tab calls `rocketchatSearch.getProvider`, then `rocketchatSearch.search` with the room id. | 7 |
| Spotlight (people and rooms) | `spotlight` (`packages/rocketchat-ui-sidenav/client/toolbar.js`, `packages/rocketchat-ui-message/client/popup/messagePopupConfig.js`). REST `spotlight` in `packages/rocketchat-api/server/v1/misc.js`. | todo | 7 |
| Reactions | `setReaction` (`packages/rocketchat-reactions/client/init.js`, `packages/rocketchat-ui/client/lib/chatMessages.js`, `packages/rocketchat-reactions/server/setReaction.js`). REST `chat.react` wraps it. | partial. Add-reaction opens the emoji picker and calls `chat.react` with `:shortcode:`. Existing reactions draw the emojione image. | 8 |
| Notifications and tray | Stream `stream-notify-user` event `notification` (`packages/rocketchat-lib/server/functions/notifications/desktop.js`). The web client shows a browser notification. zocket draws its own tray. Audio event: `audioNotification`. Per-room prefs are on the subscription and `saveNotificationSettings`. | partial. Subscribes to `notification` and `audioNotification`. Focus, busy and `muteFocusedConversations` follow `notification.js`. The account test button shows a desktop notification. Room notification settings call `saveNotificationSettings`, `saveDesktopNotificationDuration` and `saveAudioNotificationValue`. The tray is the bold Z, with the unread/mention badge from `client/startup/unread.js`. Windows sets a taskbar overlay for that badge. | 9 |
| User status and presence | `UserPresence:setDefaultStatus` (`packages/rocketchat-ui-utils/client/lib/AccountBox.js`). Package `konecty:user-presence` started in `server/startup/presence.js`. Publication `activeUsers` (`server/publications/activeUsers.js`). There is no `stream-user-presence` in 0.74.3. | todo | 10 |
| Avatars | `GET /avatar/:username` (`server/startup/avatar.js`). Unauthenticated access still works and logs a deprecation warning. Also `users.getAvatar` and `users.setAvatar`. | todo | 10 |
| Pinned messages | `pinMessage` / `unpinMessage` (`packages/rocketchat-message-pin/`). Publication `pinnedMessages`. REST `chat.pinMessage` / `chat.unPinMessage`. | partial. The flex tab subscribes to `pinnedMessages`. Pin and unpin from the message menu stay on REST. | 11 |
| Starred messages | `starMessage` (`packages/rocketchat-message-star/client/actionButton.js`). Publication `starredMessages`. REST `chat.starMessage` / `chat.unStarMessage`. | partial. The flex tab subscribes to `starredMessages`. Star and unstar from the message menu stay on REST. | 11 |
| Read receipts | Method `getReadReceipts` (`imports/message-read-receipt/server/api/methods/getReadReceipts.js`). Setting `Message_Read_Receipt_Enabled` defaults to false. UI: `imports/message-read-receipt/client/`. | todo | 11 |
| Emoji and custom emoji | `listEmojiCustom` via the `call` helper (`packages/rocketchat-emoji-custom/client/lib/emojiCustom.js`). Admin publication `fullEmojiData`. Stream `stream-notify-logged` events `updateEmojiCustom` and `deleteEmojiCustom`. Standard emoji is local (`packages/rocketchat-emoji-emojione`). | partial. Emojione 2.2.7 images for `:shortcode:` and unicode emoji in messages, and for reactions. The picker has the 0.74.3 categories, search, recent list, and skin tone. The custom (`rocket`) tab is on screen and empty; `listEmojiCustom` is not called. | 11 |
| User info | Publication `fullUserData` (`packages/rocketchat-ui-flextab/client/tabs/userInfo.js`). Method `getFullUserData`. REST `users.info`. | todo | 11 |
| Preferences and profile | `saveUserPreferences` (`packages/rocketchat-ui-account/client/accountPreferences.js`). `saveUserProfile` (`packages/rocketchat-ui-account/client/accountProfile.js`). | todo | 11 |
| Slash commands | Method `slashCommand` (`packages/rocketchat-utils/lib/slashCommand.js`). One of the few REST calls the web client makes: `commands.list` (`packages/rocketchat-lib/client/lib/startup/commands.js`). | todo | 11 |
| 2FA (TOTP) | `packages/rocketchat-2fa/client/TOTPPassword.js` retries login as `{ totp: { code, login } }` after `totp-required`. Server: `packages/rocketchat-2fa/server/loginHandler.js`. REST login accepts `code` and rewrites it the same way. Account page: `2fa:enable`, `2fa:validateTempToken`, `2fa:disable`, `2fa:regenerateCodes`, `2fa:checkCodesRemaining` (`packages/rocketchat-2fa/client/accountSecurity.js`). | partial. My Account > Security follows that page (disabled, QR registration, backup codes, disable and regenerate). Login sends `code` on `POST /api/v1/login` after `totp-required`. Not exercised on a live server here. | 11 |
| LDAP | `Meteor.loginWithLDAP` (`packages/rocketchat-ldap/client/loginHelper.js`, `packages/rocketchat-ldap/server/loginHandler.js`) when `LDAP_Enable` is true. | todo | 11 |
| SAML | Browser flow under `/_saml/`, then DDP login `{ saml, credentialToken }` (`packages/meteor-accounts-saml/server/saml_server.js`). | todo | 11 |
| OAuth (Google, GitHub, Facebook, custom) | Meteor OAuth plus `packages/rocketchat-custom-oauth/client/custom_oauth_client.js`. Service list: `packages/rocketchat-ui-login/client/login/services.js`. Public REST: `settings.oauth`, `service.configurations`. | todo | 11 |
| CAS, Crowd, iframe, token, Blockstack | CAS `/_cas/` (`packages/rocketchat-cas`). Crowd: `loginWithCrowd`. Also `iframe`, `login-token`, `blockstack` login handlers. | todo | 11 |
| Snippets | `snippetMessage`, publications `snippetedMessages` / `snippetedMessage`, download `GET /snippet/download`. | todo | 11 |
| E2E encryption | `packages/rocketchat-e2e` methods and REST `e2e.*`. Key requests on `stream-notify-room` / `e2ekeyRequest`. | todo | 11 |
| WebRTC calls | `stream-notify-room` and `stream-notify-user` event `webrtc` (`packages/rocketchat-webrtc/client/WebRTCClass.js`). | todo | 11 |
| Livechat agent console | Methods and publications under `livechat:*`. Separate from ordinary rooms (`t: 'l'`). | todo | 11 |
| Admin (users, rooms, settings, integrations) | Methods such as `saveSettings`, `insertOrUpdateUser`, `getStatistics`, `sendInvitationEmail`. REST `/api/v1` admin routes mirror many of them. The web admin UI uses the methods. | todo | 11 |

## Screen and element replica

Gate 2 copies the 0.74.3 web client (as the desktop app shows it) instead of the earlier mock. Sizes below are the CSS variables in `packages/rocketchat_theme` at tag 0.74.3. `done` means the element is on screen in the original place and does its job. `partial` means it is in the right place and does something smaller than the original. `todo` means it is not on screen yet, or the control is visible and opens a shell that says it is not wired.

| Screen / element | Source | zocket |
| --- | --- | --- |
| Native window frame (move, resize, min, max, close) | Rocket.Chat.Electron 2.17.11 window. The web client has no title bar of its own. The CSS comment at `sidebar-header.css` treats the Electron server strip as 68px. | done |
| Menu bar | `Rocket.Chat.Electron` 2.17.11 `src/scripts/menus.js` and `src/i18n/lang/ja.i18n.json`. File, Edit, View, Window, Help. Slint `MenuBar` is the native bar on Windows and a drawn bar elsewhere. | partial. The Windows item list, mnemonics, and shortcuts match 2.17.11. Labels follow the OS locale (Japanese when `LANG`/`ZOCKET_LANG` is `ja`, or the Windows UI language). Reload refetches the open room. Minimize, close, quit, add server, zoom, and the first eight server radio items work. Help → About opens the 2.17.11 about dialog (version, check for updates, startup checkbox, copyright, AboutSlint). DevTools, back/forward, and certificates have no web view to drive, so they show a notice. There is no update feed, so Check for Updates reports that none are available. |
| Server strip, 68px, current server and add | Electron shell `src/scripts/sidebar.js` and `src/stylesheets/pages/app/sidebar.less`. | partial. Saved servers, the active bar, mention badge, and `+`. `+` and File → Add new server open the add-server page. A right click offers reload, remove, and devtools (devtools is a notice). Ctrl+1 through Ctrl+8 select the first eight. |
| Add server | `src/scripts/addServerView.js` and `servers.js` `validateHost`: `GET {origin}/api/info`, then the rewrite rules (`https://`, `.rocket.chat`). | partial. The landing card matches that form (prompt, underline field, Connect / Validating / Invalid url, the same error strings). A 2xx response adds the server and opens its login. Basic auth is sent on `/api/info` only. |
| About | `src/scripts/aboutDialog.js` and `src/stylesheets/dialogs/about.less`. | partial. 400px card with the logo, version, Check for Updates, the startup checkbox, copyright, and AboutSlint. Checking does not call electron-updater. |
| Tray menu | `src/scripts/tray.js`. Show or Hide from `isMainWindowVisible`, then Quit. A click toggles the window. With the tray on, closing the window hides it. | partial. The menu is Show/Hide and Quit in the 2.17.11 strings. A click toggles. Close hides while the tray icon is on and quits on Linux when it is off (Windows minimizes). |
| Login card | `packages/rocketchat-ui-login`, `#login-card` max-width 520px, padding 20px, radius 2px. Page background and logo are the server assets. | partial. Dark page, the 0.74.3 logo, email/username, password, Login, Register, Forgot password. The server URL lives on the add-server page. Register and Forgot password say they are not wired. |
| Sidebar 280px, `#2f343d` | `--sidebar-width`, `--sidebar-background`. At `>= 1372px` the sidebar becomes 20%. | done at 1280 and 1024 (both are under 1372, so 280px). |
| Sidebar header: avatar, status, toolbar | `sidebarHeader.js` order: magnifier, globe, list-alt, sort, edit-rounded, menu. There is no home icon in 0.74.3. | partial. Search filters the list. View mode toggles medium/condensed. Sort reverses the current list (not the activity/alphabetical menu). Directory and create open those screens. Menu logs out. |
| Room groups | `defaultRoomTypes.js` plus settings: group by type on, favorites on, unread-on-top off. Default view mode is medium (`sidebarViewMode` default `medium`). | done for Channels, Private Groups, Direct Messages, and Favorites when a room is favorited. Unread-on-top stays off. |
| Room header, min height 60px, white | `header.css`, `defaultTabBars.js`, `TabBar.size` default 4. Favorite star is separate, on the left. | partial. Star calls DDP `toggleFavorite`. Visible actions for a channel: Room Info, Search, Members, Add users, then the kebab (files, mentions, starred, shortcuts, pinned, notifications). No threads or discussions (not in 0.74.3). No video button (WebRTC is off by default). |
| Message list | `.message` padding `8px 50px 4px 70px`, avatar 36px at left 24px. Grouping is same sender inside a few minutes. Date separator. System lines italic. | partial. Text, grouping, date (`November 19, 2026`), and system lines (`joined the channel`) are in. Avatars are a single blue initial, not `/avatar/:username`. Mentions are filled chips (`@user` at 20% `#1d74f5` with `#13679a` text, own mentions `#13679a`, `@all`/`@here` `#9c27b0`). `:shortcode:` and unicode emoji are emojione images, 44px when the message is only emoji. Reactions are emojione chips. No alias chip or read receipts. Drag-select covers every line of one plain message; a message with a chip selects each text run. Copy message / Copy all text are on the context menu. A drag across messages is still not possible in Slint 1.19. |
| Unread divider | `.first-unread` red rule. | todo |
| Composer | `message-box.css`: padding 24px, border 2px `#cbced1`, radius 2px. Emoji, textarea, and either `+` or send. | partial. Emoji is on the left inside the box and opens the 0.74.3 picker; a pick inserts `:shortcode:` (with `_toneN` when a skin tone is selected). The placeholder is `Message` / `メッセージ`. The microphone and `+` sit on the right when the field is empty; send replaces them when there is text. A formatting row sits under the box. Ordinary keys are passed through to the field (a previous handler consumed them, so Windows could not type). Enter sends, Shift+Enter inserts a newline, and Enter during an IME preedit is left to the IME. The microphone records with `parecord`, encodes `audio/mp3`, and uploads with `POST /api/v1/rooms.upload/:rid` (the route that calls `sendFileMessage`). An `audio_url` attachment draws a play control. The picker inserts at the end of the field. |
| Flex tab, 400px | `--flex-tab-width`. | partial. Room info, members, files, search, starred, pinned and mentions use the 0.74.3 layouts and the calls those templates make (`getUsersOfRoom`, `roomFilesWithSearchText`, `rocketchatSearch.search`, `starredMessages`, `pinnedMessages`, `mentionedMessages`). Room info can hide, leave and delete (`hideRoom`, `leaveRoom`, `eraseRoom`). Edit, add users, shortcuts and notifications stay shells. Directory and create are their own pages. |
| Japanese IME | Composer `TextInput.preedit-text`. | done. Same Enter policy as the spike. Not re-tested on Windows in this gate. |

## Gate order

1. Slint is the UI (latest 1.x, at least 1.19): most stable Japanese IME of Slint/GPUI/Iced, lowest RAM, stable 1.x API, built-in tray, virtualized ListView, royalty-free license with the AboutSlint widget on the About screen. Gate 1 is the Slint spike (room list, 300-message virtualized list, composer, Windows and Linux measurements), then login/session against the dev server. Password login, resume, and logout. The Rust workspace (protocol trait, `reqwest`, DDP over `tokio-tungstenite`, SQLite) lands with login because login needs it.
2. Room list: channels, private groups, DMs, create/join/leave/hide, favorites.
3. History and realtime, including the typing indicator.
4. Send, edit, delete. Include a Japanese-text round trip.
5. Unread counts, mention badges, mark read / mark unread, mentions list.
6. File and image upload and view.
7. Message search and spotlight.
8. Reactions.
9. Notifications and tray.
10. User status, presence, and avatars.
11. Everything else in the table: pins, stars, read receipts, emoji, user info, preferences, slash commands, 2FA and external login, snippets, E2E, WebRTC, livechat, admin.

## Screens (docs/screens)

`docs/screens/<name>/official.png` is the 0.74.3 web client in headless Chrome (ja, 1212x800 web view) plus the Rocket.Chat.Electron 2.17.11 server strip, 1280x800. `zocket.png` is `zocket-ui --screen <name> --snapshot` through FemtoVG on Xvfb with the menu bar hidden. `diff.png` marks pixels whose largest channel difference is over 32/255; the percentage is the share of such pixels. Both sides run against the same dev server minutes apart. zocket now follows the 0.74.3 / 2.17.11 stack: Segoe UI for Latin (Selawik where fontconfig substitutes it, then Roboto, Oxygen, Ubuntu, Noto Sans) and Meiryo UI, then Yu Gothic UI, then Noto Sans CJK JP for Japanese. Line height stays on the Latin face. The checked-in diffs were captured when both sides drew Latin with Noto Sans. Text anti-aliasing alone keeps every screen above 0%. No screen is pixel-identical yet; `close` means no structural difference was found by eye in the side-by-side.

Regenerate: `node tools/screens/official.mjs`, `python3 tools/screens/compare.py compose`, `tools/screens/zocket.sh`, `python3 tools/screens/compare.py diff`.

| Screen | Status | Diff | Remaining difference |
| --- | --- | --- | --- |
| `account-preferences` | close | 3.24% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `account-profile` | close | 1.54% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `account-security` | partial | 23.38% | centered 649px column with the disabled, QR and enabled states. The checked-in diff is still the old text-only page. A direct `/account/security` load in 0.74.3 leaves the room sidebar up because that template does not call `SideNav.openFlex`; opening Security from My Account keeps the account nav |
| `account-tokens` | close | 1.41% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `admin-info` | todo | 36.18% | Administration not built |
| `composer-actions` | close | 7.03% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `create-channel` | partial | 14.50% | form is the 0.74.3 create page (private, read-only, broadcast, name, invites). The checked-in diff is still the old notice |
| `directory` | partial | 14.64% | channels and users via `browseChannels`, with search and sort. The checked-in diff is still the old notice |
| `emoji-picker` | partial | 10.36% | the window now opens the 0.74.3 picker (search, tone, ten category tabs, emojione grid). The checked-in `zocket.png` is still the previous 16-glyph popover; the diff was not regenerated in this run |
| `flex-add-users` | partial | 9.29% | note only; no user picker |
| `flex-files` | partial | 8.51% | filename search and the 50px file row; the checked-in diff was not regenerated |
| `flex-members` | partial | 11.59% | search, online/all, counter, invite; the checked-in diff was not regenerated |
| `flex-mentions` | partial | 9.68% | `mentionedMessages` drawn as message rows; the checked-in diff was not regenerated |
| `flex-notifications` | partial | 9.46% | editable desktop/audio/mobile/email form; the checked-in diff is still the old note |
| `flex-otr` | partial | 2.17% | Start / wait / Refresh / End follow `otrFlexTab`. Handshake is `stream-notify-user` `otr` with P-256 ECDH and AES-GCM. Not exercised on a live server here |
| `flex-pinned` | partial | 9.48% | `pinnedMessages` drawn as message rows; the checked-in diff was not regenerated |
| `flex-room-info` | partial | 12.31% | avatar, description, announcement, topic, edit/hide/leave/delete; the checked-in diff was not regenerated |
| `flex-search` | partial | 9.33% | `rocketchatSearch.search`; the checked-in diff was not regenerated |
| `flex-shortcuts` | partial | 9.46% | list of shortcuts, not the 0.74.3 table |
| `flex-starred` | partial | 9.79% | `starredMessages` drawn as message rows; the checked-in diff was not regenerated |
| `flex-user-info` | partial | 3.86% | name/status only; 0.74.3 card not built |
| `forgot-password` | close | 0.95% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `header-kebab-channel` | close | 6.91% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `header-kebab-direct` | close | 1.76% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `home` | close | 1.87% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `login` | close | 0.91% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `message-hover` | close | 14.86% | hover bar (add reaction, menu) as 0.74.3; diff is message state left by the action checks |
| `message-menu` | close | 15.35% | items, order, permissions and red delete as 0.74.3; target message differs (own vs other user's) |
| `register` | close | 1.14% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `room-archived` | close | 1.46% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `room-channel` | close | 6.68% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `room-direct` | close | 1.52% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `room-group` | close | 1.56% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `room-readonly` | close | 1.53% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `sidebar-options` | close | 6.61% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `sidebar-search` | partial | 8.88% | search field filters the list; 0.74.3 spotlight results list not built |
| `sidebar-sort` | close | 5.85% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `sidebar-user-menu` | close | 6.51% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
| `sidebar-view-mode` | close | 6.80% | layout, sizes, icons and colors follow the 0.74.3 DOM; fonts and anti-aliasing differ |
