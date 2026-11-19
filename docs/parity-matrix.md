# Parity matrix (server 0.74.3)

The "calls" column is what the web client bundled in 0.74.3 actually uses. Desktop 2.17.11 loads that client. Paths are relative to tag `0.74.3`. REST routes exist for many of the same actions and are listed when they are the practical equivalent for a native client; the web client still uses the DDP method.

zocket status is `todo` until a later gate lands the feature. Threads and discussions are `n/a`: they are not in this server.

| Feature | Calls used by the 0.74.3 client | zocket | Gate |
| --- | --- | --- | --- |
| Password login | DDP `login` via `Meteor.loginWithPassword`. Form: `packages/rocketchat-ui-login/client/login/form.js`. REST wrapper `POST /api/v1/login` in `packages/rocketchat-api/server/api.js` (not used by the web form). | todo | 1 |
| Resume session and logout | Meteor resume token (`{ resume }` on `login`). REST uses the same token as `X-Auth-Token` plus `X-User-Id` (`getUserAuth` in `packages/rocketchat-api/server/api.js`). Logout: DDP `logout`, `POST /api/v1/logout`. | todo | 1 |
| Japanese IME | Client-side. The server stores UTF-8 message bodies. Usernames default to `^[0-9a-zA-Z-_.]+$` (`UTF8_Names_Validation`). Gate 1 measures IME in the widget spike; sending Japanese text is checked again with send. | todo | 1 |
| Room list (channel, private group, DM) | Methods `subscriptions/get` and `rooms/get` through `CachedCollection` (`packages/rocketchat-models/client/models/CachedChatSubscription.js`, `CachedChatRoom.js`, `packages/rocketchat-ui-cached-collection/client/models/CachedCollection.js`). Server: `server/publications/subscription.js`, `server/publications/room.js`. Live updates: `stream-notify-user` events `subscriptions-changed` and `rooms-changed`. | todo | 2 |
| Create channel, private group, or DM | Methods `createChannel`, `createPrivateGroup`, `createDirectMessage` (`packages/rocketchat-lib/server/methods/`). REST wrappers the web client does not call: `channels.create`, `groups.create`, `im.create` / `dm.create`. | todo | 2 |
| Join, leave, hide room | `joinRoom`, `leaveRoom`, `hideRoom`, `openRoom`. Sidebar open state is the subscription `open` field from `subscriptions/get`. | todo | 2 |
| Favorite room | `toggleFavorite` (`server/methods/toogleFavorite.js`, client `packages/rocketchat-ui-utils/client/lib/popover.js`). | todo | 2 |
| Discussions | Not in 0.74.3 (no `prid` / discussion parent). | n/a | — |
| Threads | Not in 0.74.3 (no `tmid`). | n/a | — |
| History | `loadHistory` (`packages/rocketchat-ui-utils/client/lib/RoomHistoryManager.js`, `server/methods/loadHistory.js`). Also `loadNextMessages`, `loadSurroundingMessages`, `loadMissedMessages`. REST `channels.history` / `groups.history` / `im.history` wrap the same idea and are unused by the web client. | todo | 3 |
| Realtime messages | `stream-room-messages` subscribed per open room id (`packages/rocketchat-ui-utils/client/lib/RoomManager.js`, server `server/stream/messages.js`). Default cap is 5 open rooms (`rc-maxRoomsOpen`). Server also emits `__my_messages__`; this web client does not subscribe to it. | todo | 3 |
| Typing indicator | Client write on `stream-notify-room` event `typing` (`packages/rocketchat-ui/client/lib/msgTyping.js`). Allowed by `packages/rocketchat-notifications/server/lib/Notifications.js`. | todo | 3 |
| Send message | `sendMessage` (`packages/rocketchat-ui/client/lib/chatMessages.js`, `packages/rocketchat-lib/server/methods/sendMessage.js`). REST `chat.sendMessage` wraps it and is unused by the web client. Client `ts` must be within 60s of the server. | todo | 4 |
| Edit message | `updateMessage` (`packages/rocketchat-ui/client/lib/chatMessages.js`). REST `chat.update`. | todo | 4 |
| Delete message | `deleteMessage` (`packages/rocketchat-ui/client/lib/chatMessages.js`). Push to other clients: `stream-notify-room` event `deleteMessage` (`packages/rocketchat-lib/server/functions/deleteMessage.js`). Bulk: `deleteMessageBulk`. | todo | 4 |
| Unread counts and mention badges | Fields on the subscription document: `unread`, `userMentions`, `groupMentions`, `alert`, `ls` (`server/publications/subscription.js`). | todo | 5 |
| Mark read and mark unread | `readMessages` (`packages/rocketchat-ui-utils/client/lib/readMessages.js`). `unreadMessages` (`packages/rocketchat-message-mark-as-unread/server/unreadMessages.js`, client `popover.js`). | todo | 5 |
| Mentions list | Publication `mentionedMessages` (`packages/rocketchat-mentions-flextab/server/publications/mentionedMessages.js`, client `packages/rocketchat-mentions-flextab/client/views/mentionsFlexTab.js`). | todo | 5 |
| File and image upload | UploadFS store `Uploads`, then `sendFileMessage` (`packages/rocketchat-file-upload/client/lib/fileUploadHandler.js`, `packages/rocketchat-file-upload/server/methods/sendFileMessage.js`). Cookie `rc_uid` / `rc_token`. REST alternative unused by the web client: `POST /api/v1/rooms.upload/:rid`. | todo | 6 |
| File and image view | `GET /file-upload/:fileId/:name` (`packages/rocketchat-file-upload/server/lib/requests.js`). Message `attachments[].title_link` points here. | todo | 6 |
| Message search | `rocketchatSearch.search` (`packages/rocketchat-search/client/search/search.js`), default provider calls `messageSearch` (`packages/rocketchat-search/server/provider/defaultProvider.js`). REST `chat.search` is unused by the web client. | todo | 7 |
| Spotlight (people and rooms) | `spotlight` (`packages/rocketchat-ui-sidenav/client/toolbar.js`, `packages/rocketchat-ui-message/client/popup/messagePopupConfig.js`). REST `spotlight` in `packages/rocketchat-api/server/v1/misc.js`. | todo | 7 |
| Reactions | `setReaction` (`packages/rocketchat-reactions/client/init.js`, `packages/rocketchat-ui/client/lib/chatMessages.js`, `packages/rocketchat-reactions/server/setReaction.js`). REST `chat.react` wraps it. | todo | 8 |
| Notifications and tray | Stream `stream-notify-user` event `notification` (`packages/rocketchat-lib/server/functions/notifications/desktop.js`). The web client shows a browser notification. zocket draws its own tray. Audio event: `audioNotification`. Per-room prefs are on the subscription and `saveNotificationSettings`. | todo | 9 |
| User status and presence | `UserPresence:setDefaultStatus` (`packages/rocketchat-ui-utils/client/lib/AccountBox.js`). Package `konecty:user-presence` started in `server/startup/presence.js`. Publication `activeUsers` (`server/publications/activeUsers.js`). There is no `stream-user-presence` in 0.74.3. | todo | 10 |
| Avatars | `GET /avatar/:username` (`server/startup/avatar.js`). Unauthenticated access still works and logs a deprecation warning. Also `users.getAvatar` and `users.setAvatar`. | todo | 10 |
| Pinned messages | `pinMessage` / `unpinMessage` (`packages/rocketchat-message-pin/`). Publication `pinnedMessages`. REST `chat.pinMessage` / `chat.unPinMessage`. | todo | 11 |
| Starred messages | `starMessage` (`packages/rocketchat-message-star/client/actionButton.js`). Publication `starredMessages`. REST `chat.starMessage` / `chat.unStarMessage`. | todo | 11 |
| Read receipts | Method `getReadReceipts` (`imports/message-read-receipt/server/api/methods/getReadReceipts.js`). Setting `Message_Read_Receipt_Enabled` defaults to false. UI: `imports/message-read-receipt/client/`. | todo | 11 |
| Emoji and custom emoji | `listEmojiCustom` via the `call` helper (`packages/rocketchat-emoji-custom/client/lib/emojiCustom.js`). Admin publication `fullEmojiData`. Stream `stream-notify-logged` events `updateEmojiCustom` and `deleteEmojiCustom`. Standard emoji is local (`packages/rocketchat-emoji-emojione`). | todo | 11 |
| User info | Publication `fullUserData` (`packages/rocketchat-ui-flextab/client/tabs/userInfo.js`). Method `getFullUserData`. REST `users.info`. | todo | 11 |
| Preferences and profile | `saveUserPreferences` (`packages/rocketchat-ui-account/client/accountPreferences.js`). `saveUserProfile` (`packages/rocketchat-ui-account/client/accountProfile.js`). | todo | 11 |
| Slash commands | Method `slashCommand` (`packages/rocketchat-utils/lib/slashCommand.js`). One of the few REST calls the web client makes: `commands.list` (`packages/rocketchat-lib/client/lib/startup/commands.js`). | todo | 11 |
| 2FA (TOTP) | `packages/rocketchat-2fa/client/TOTPPassword.js` retries login as `{ totp: { code, login } }` after `totp-required`. Server: `packages/rocketchat-2fa/server/loginHandler.js`. REST login accepts `code` and rewrites it the same way. | todo | 11 |
| LDAP | `Meteor.loginWithLDAP` (`packages/rocketchat-ldap/client/loginHelper.js`, `packages/rocketchat-ldap/server/loginHandler.js`) when `LDAP_Enable` is true. | todo | 11 |
| SAML | Browser flow under `/_saml/`, then DDP login `{ saml, credentialToken }` (`packages/meteor-accounts-saml/server/saml_server.js`). | todo | 11 |
| OAuth (Google, GitHub, Facebook, custom) | Meteor OAuth plus `packages/rocketchat-custom-oauth/client/custom_oauth_client.js`. Service list: `packages/rocketchat-ui-login/client/login/services.js`. Public REST: `settings.oauth`, `service.configurations`. | todo | 11 |
| CAS, Crowd, iframe, token, Blockstack | CAS `/_cas/` (`packages/rocketchat-cas`). Crowd: `loginWithCrowd`. Also `iframe`, `login-token`, `blockstack` login handlers. | todo | 11 |
| Snippets | `snippetMessage`, publications `snippetedMessages` / `snippetedMessage`, download `GET /snippet/download`. | todo | 11 |
| E2E encryption | `packages/rocketchat-e2e` methods and REST `e2e.*`. Key requests on `stream-notify-room` / `e2ekeyRequest`. | todo | 11 |
| WebRTC calls | `stream-notify-room` and `stream-notify-user` event `webrtc` (`packages/rocketchat-webrtc/client/WebRTCClass.js`). | todo | 11 |
| Livechat agent console | Methods and publications under `livechat:*`. Separate from ordinary rooms (`t: 'l'`). | todo | 11 |
| Admin (users, rooms, settings, integrations) | Methods such as `saveSettings`, `insertOrUpdateUser`, `getStatistics`, `sendInvitationEmail`. REST `/api/v1` admin routes mirror many of them. The web admin UI uses the methods. | todo | 11 |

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
