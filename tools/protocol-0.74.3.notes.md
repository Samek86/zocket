These notes are hand-checked against tag `0.74.3` (`202a465f1c0700b2decd5f904f11794f286aae76`). The tables below are generated. Re-running the extractor keeps this section.

### What the official client actually does

Desktop app **2.17.11** loads the web client that is bundled inside server 0.74.3. That client is a Meteor app. Chat state moves over DDP (methods, publications, and streams), not over REST.

`RocketChat.API.v1.get/post` appears in client code only for slash-command metadata:

- `GET commands.list` in `packages/rocketchat-lib/client/lib/startup/commands.js`
- `GET commands.get` in `packages/rocketchat-apps/client/communication/websockets.js`

Everything else a person does in the UI — login, room list, history, send, edit, delete, reactions, search, preferences — is a `Meteor.call`, a publication, or a stream. Most `/api/v1` routes are thin wrappers that `Meteor.call` the same methods (`Meteor.runAsUser`). A native client can use those REST wrappers for request/response work. It still has to speak DDP for the live room list and live messages, because that is what the server pushes.

### Login and session

Password login from the form is `Meteor.loginWithPassword` in `packages/rocketchat-ui-login/client/login/form.js`. Meteor's `accounts-password` package (not in this tree) implements the DDP method `login`. The password is sent as `{ digest, algorithm: "sha-256" }` from the web client. The REST handler also accepts a plaintext string and lets Meteor hash it.

`POST /api/v1/login` (`packages/rocketchat-api/server/api.js`, `loginCompatibility`) accepts a JSON body with `user` or `username` or `email`, plus `password`, and an optional `code`. It rewrites that into a `login` method call:

- `{ user, password }` for a normal password login (`user` is `{ username }` or `{ email }`)
- `{ totp: { code, login: { user, password } } }` when `code` is present

The success body is `{ status: "success", data: { userId, authToken, me } }`. Later REST calls send `X-User-Id` and `X-Auth-Token`. `getUserAuth` hashes the token with `Accounts._hashLoginToken` and matches `services.resume.loginTokens.hashedToken`.

Resume: the web client stores the Meteor login token and resumes with `{ resume: token }` on the `login` method. The same token is the REST `authToken`. Logout is DDP `logout`, or `POST /api/v1/logout`. `GET /api/v1/logout` still works and logs a Restivus warning that GET logout will be removed.

Registration from the form is the method `registerUser` (`server/methods/registerUser.js`), then `loginWithPassword`. Password reset is `sendForgotPasswordEmail`.

**2FA (TOTP).** Present, off unless `Accounts_TwoFactorAuthentication_Enabled` is set. `packages/rocketchat-2fa/server/loginHandler.js` registers a `totp` login handler and an `onValidateLogin` callback. A password login for a user with TOTP enabled throws `totp-required` until the client retries with `{ totp: { code, login } }`. A bad code throws `totp-invalid`. The web client patches `Meteor.loginWithPassword` in `packages/rocketchat-2fa/client/TOTPPassword.js` to show the code prompt and call `loginWithPasswordAndTOTP`. Backup codes live on `services.totp.hashedBackup`. Methods: `2fa:enable`, `2fa:disable`, `2fa:validateTempToken`, `2fa:checkCodesRemaining`, `2fa:regenerateCodes` (see `packages/rocketchat-2fa/server/methods/`).

**LDAP.** When `LDAP_Enable` is true the form calls `Meteor.loginWithLDAP` (`packages/rocketchat-ldap/client/loginHelper.js`) instead of `loginWithPassword`. The DDP payload is `{ ldap: true, username, ldapPass, ldapOptions }`. The server handler is `packages/rocketchat-ldap/server/loginHandler.js`. If LDAP is disabled, or the user is missing and `LDAP_Login_Fallback` is true, it falls through to a normal password login.

**Crowd.** Same switch in the login form when `CROWD_Enable` is true: `Meteor.loginWithCrowd` (`packages/rocketchat-crowd/client/loginHelper.js`, handler in `packages/rocketchat-crowd/server/crowd.js`).

**SAML.** HTTP under `/_saml/<action>/<provider>/<credentialToken>` (`packages/meteor-accounts-saml/server/saml_server.js`). The browser comes back with a `credentialToken`. The DDP login payload is `{ saml: true, credentialToken }`. Logout can call the method `samlLogout`. IdP-initiated login redirects to `/?saml_idp_credentialToken=`.

**CAS.** HTTP under `/_cas/<token>` (`packages/rocketchat-cas/server/cas_server.js`). The ticket is validated against `CAS_base_url`, then a DDP login handler reads the credential token. Gated by `CAS_enabled`.

**OAuth.** Meteor accounts OAuth plus `rocketchat-grant-google`, `rocketchat-grant-github`, `rocketchat-grant-facebook`, and `rocketchat-custom-oauth`. The login screen lists `ServiceConfiguration` records (`packages/rocketchat-ui-login/client/login/services.js`). Custom services call `Meteor.loginWith<Name>` (`packages/rocketchat-custom-oauth/client/custom_oauth_client.js`), which is a browser redirect, then the standard OAuth DDP login. `GET /api/v1/settings.oauth` and `GET /api/v1/service.configurations` expose the public service list to non-Meteor clients.

**Other handlers in this tree.** `iframe` (`packages/rocketchat-iframe-login`), `login-token` (`packages/rocketchat-token-login`), `blockstack` (`packages/rocketchat-blockstack`). None of these are REST.

### Room list, history, realtime

There is no `tmid` and no discussion parent (`prid`) anywhere in 0.74.3. Threads and discussions are not features of this server.

The sidebar is two `CachedCollection`s (`packages/rocketchat-models/client/models/CachedChatSubscription.js` and `CachedChatRoom.js`). The default method names are `subscriptions/get` and `rooms/get` (`packages/rocketchat-ui-cached-collection/client/models/CachedCollection.js`). Implementations: `server/publications/subscription.js` and `server/publications/room.js` (those files register methods, not publications, despite the directory). After login the client calls the method with no arguments, then syncs with `updatedAt`. Live updates are `stream-notify-user` events `subscriptions-changed` and `rooms-changed` (`Notifications.onUser` from the cached collection).

Opening a room calls `loadHistory(rid, end, limit, ls)` (`packages/rocketchat-ui-utils/client/lib/RoomHistoryManager.js`). Newer messages while the room is open come from `stream-room-messages`, subscribed per room id (`packages/rocketchat-ui-utils/client/lib/RoomManager.js`). The server also emits `__my_messages__` (`server/stream/messages.js`); the 0.74.3 web client never subscribes to that event. `RoomManager` keeps at most `rc-maxRoomsOpen` streams (default 5). Catch-up on focus is `loadMissedMessages`. Deletes are not separate DDP changed messages for the open room: the client listens for `stream-notify-room` events `deleteMessage` and `deleteMessageBulk`.

Typing is a client write on `stream-notify-room`, event `{rid}/typing`, from `packages/rocketchat-ui/client/lib/msgTyping.js`. The server allows it in `packages/rocketchat-notifications/server/lib/Notifications.js` (`allowWrite` for `typing` and `webrtc`). `stream-notify-room-users` is not readable by clients (`allowRead('none')`); a write there is fanned out to `stream-notify-user`.

### Files, avatars, presence

The web client does not upload through `POST /api/v1/rooms.upload/:rid`. It uses UploadFS (`jalik:ufs`) via `packages/rocketchat-file-upload/client/lib/fileUploadHandler.js`, then the method `sendFileMessage`. While logged in it sets cookies `rc_uid` and `rc_token`. Downloads are `GET /file-upload/:fileId/:name` (`packages/rocketchat-file-upload/server/lib/requests.js`), authorized by that cookie or the same query params. `rooms.upload/:rid` is the straightforward multipart alternative for a native client, and it ends in the same `sendFileMessage` method.

Avatars are `GET /avatar/:username` (`server/startup/avatar.js`). Unauthenticated access still works in 0.74.3 and logs a warning that it will be blocked later. `GET /api/v1/users.getAvatar` also exists.

Presence is the `konecty:user-presence` package started from `server/startup/presence.js`, not a `stream-user-presence` (that name is not in this tree). The UI sets the default status with `UserPresence:setDefaultStatus` (`packages/rocketchat-ui-utils/client/lib/AccountBox.js`). The `activeUsers` publication is part of the same story.

### Oddities worth knowing before writing a client

- `GET /api/permissions` prints a warning that it was to be removed after 0.69, and it is still mounted. `permissions.list` is marked deprecated and was planned for removal at 0.85 (`packages/rocketchat-api/server/v1/permissions.js`). `permissions.listAll` is the replacement. All three still respond.
- `dm.*` and `im.*` are the same handlers registered twice (`packages/rocketchat-api/server/v1/im.js`).
- `GET /api/info` (no version) returns only `{ version }` unless the caller is an admin, which receives `RocketChat.Info`. `GET /api/v1/info` is a separate route.
- Default REST rate limit is 10 calls per 60 seconds per route per IP (`API_Enable_Rate_Limiter_Limit_Calls_Default` in `packages/rocketchat-lib/server/startup/settings.js`). The dev compose file raises it.
- `sendMessage` rejects a client `ts` more than 60 seconds off the server clock (`packages/rocketchat-lib/server/methods/sendMessage.js`).
- Read receipts exist (`imports/message-read-receipt/`, method `getReadReceipts`) but `Message_Read_Receipt_Enabled` defaults to false.
- E2E is room-key based (`packages/rocketchat-e2e`, REST `e2e.*`, stream event `e2ekeyRequest`). Easy to get wrong; not required to log in or to send a normal message.
- `robot.modelCall` (`packages/rocketchat-lib/server/methods/robotMethods.js`) can invoke arbitrary model methods for a user with the `robot` role. A normal client should never call it.
- GraphQL is mounted at `/api/graphql` (`packages/rocketchat-graphql/server/api.js`). The web chat client does not use it.
- Apps have their own API at `/api/apps` (`packages/rocketchat-apps/server/communication/rest.js`), not under v1. Incoming integrations are `/hooks/...` (`packages/rocketchat-integrations/server/api/api.js`).
- Username validation defaults to `^[0-9a-zA-Z-_.]+$` (`UTF8_Names_Validation`). Message bodies are UTF-8. Japanese input is a client IME problem, not a server charset problem.
- The filename `server/methods/toogleFavorite.js` is a typo. The method name is `toggleFavorite`.
