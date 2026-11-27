# Parity audit: zocket vs Rocket.Chat 0.74.3

Audit of every user-visible behavior of the web client bundled in Rocket.Chat **0.74.3** (commit `202a465`, the `0.74.3` tag), checked against this worktree. The source of each row is the client code under `packages/rocketchat-*/client`, `client/`, and `imports/*/client`, not the older gate table in `docs/parity-matrix.md`.

`done` means a person can reach the control by click or key and it does the 0.74.3 job. The call column is the DDP method the web client uses, or the REST route that wraps that method when the result is the same. `partial` means the control is on screen, or the code exists, but the job is incomplete or cannot be finished from the UI. `missing` means it is not reachable. `n/a` means 0.74.3 does not have it (threads and discussions: no `tmid` / `prid` in this client).

A unit test is recorded only when it asserts that behavior. A test of a parser does not make a missing screen tested.

Desktop shell items (tray, taskbar badge) are included because this client replaces Rocket.Chat.Electron 2.17.11, which loads this web client. The Electron repo is not in the 0.74.3 tree; those rows cite the web client's unread and notification code plus the zocket shell.

## Summary

| | done | partial | missing | n/a | rows |
| --- | ---: | ---: | ---: | ---: | ---: |
| Login, session, shell | 18 | 1 | 4 | 0 | 23 |
| Sidebar and directory | 20 | 0 | 0 | 0 | 20 |
| Room header and flex tabs | 33 | 0 | 1 | 0 | 34 |
| Composer, popups, shortcuts | 45 | 0 | 0 | 0 | 45 |
| Messages | 35 | 0 | 0 | 2 | 37 |
| Account (preferences, profile, security, tokens, integrations) | 36 | 0 | 0 | 0 | 36 |
| Room notifications and toasts | 10 | 0 | 0 | 0 | 10 |
| Members, user card, presence | 12 | 0 | 1 | 1 | 14 |
| Files, markdown, emoji, previews | 21 | 1 | 0 | 0 | 22 |
| Admin | 15 | 1 | 4 | 0 | 20 |
| Livechat agent console | 7 | 0 | 11 | 0 | 18 |
| **Total** | **252** | **3** | **21** | **3** | **279** |

252 of 276 in-scope rows are done (91%). 3 are partial. 21 are missing. Threads, discussions, and the members-card admin block are the `n/a` rows. A row is one user-visible control or screen, not a whole gate.

## Work queue

Missing and partial rows, usability first. This is the order later PRs should take. Admin and livechat sit at the end.

1. **Sidebar room menu** (done). The room-row kebab (`crates/zocket-ui/ui/sidebar.slint`) opens hide, mark read, mark unread, favorite, and leave (`group.rs` `room_menu`, `main.rs` `run_room_menu`). The calls are `hideRoom`, `readMessages`, `unreadMessages`, `toggleFavorite`, and `leaveRoom`.
2. **Spotlight in the sidebar** (done). Ctrl+P / Ctrl+K opens the toolbar field. The list is the local subscriptions (unread, then `ls`, 20, excluding the open room; `#` channels, `@` direct messages) plus DDP `spotlight` when fewer than 20 match. A person opens or creates the DM. A room that is not subscribed is joined. `spotlight.rs` `spotlight_sidebar_params`, `client.rs` `spotlight_sidebar`, `main.rs` `open_spotlight`, `view.rs` `paint_spotlight`.
3. **Mark all as read** (done). Shift+Esc and Ctrl+Esc ask `Clear_all_unreads_question`, then call `readMessages` for every open room with `alert` or `unread`. The shortcut does nothing when the unread badge is blank, and Escape while editing a message stays with the composer. `notify.rs` `mark_all_read_rids`, `ddp.rs` `read_messages_params`, `main.rs` `ask_mark_all_read`.
4. **Add users** (done). The header and the members button open the invite tab. The field subscribes to `userAutocomplete` and Add calls DDP `addUsersToRoom`. `room_edit.rs` `add_users_to_room_params`, `client.rs` `add_users_to_room`, `main.rs` `invite_add`, `room-edit.slint` `InvitePanel`.
5. **Room info edit** (done). Edit saves each changed field with DDP `saveRoomSettings` (name, topic, announcement, description, type, read-only, react-when-read-only, system messages, encryption, join code, retention). Archive confirms, then calls `archiveRoom` or `unarchiveRoom`. Permissions follow `channelSettings.js`. `room_edit.rs` `diff_room_edit`, `client.rs` `save_room_setting`, `view.rs` `begin_room_edit`, `main.rs` `save_room_edit`, `room-edit.slint` `RoomEditFields`.
6. **Jump to a message** (done). Search, starred, pinned, and mentions open Jump to message. The call is DDP `loadSurroundingMessages(message, 50)`. A message already on screen is scrolled to and highlighted. Otherwise the room list is replaced (`moreBefore` / `moreAfter`). `moreAfter` keeps Jump to recent messages up; that click reloads the latest `loadHistory`. `history.rs` `surrounding_params`, `client.rs` `load_surrounding`, `main.rs` `jump_to_message`, `room.slint`. Mentions, starred, and pinned add 50 to the publication limit when `.js-list` is scrolled to the bottom while that page is full (`history.rs` `flex_list_pages`, `scroll.rs` `reached_bottom`). Search adds the provider `PageSize` (default 10) to `limit` the same way (`history.rs` `next_search_limit`). Scrolling the message list to the bottom while `moreAfter` is set calls `loadNextMessages(rid, newestTs, 50)` (`history.rs` `next_params`, `main.rs` `load_next`). A page shorter than 50 clears `hasMoreNext`. After the DDP socket drops and connects again, `loadMissedMessages` runs for the open room from the newest message that is not a `temp` row (`history.rs` `missed_cursor`, `main.rs` `load_missed`).
7. **Mark message unread** (done). The menu calls DDP `unreadMessages` with the message and returns home. `ddp.rs` `unread_messages_params`, `client.rs` `mark_message_unread`, `view.rs` `settle_unread`.
8. **Ignore on the message menu** (done). The row is Ignore or Unignore from `subscription.ignored`. Both call DDP `ignoreUser`. `ddp.rs` `ignore_user_params`, `client.rs` `set_ignore`, `view.rs` `ignore_menu_id`.
9. **Reply and quote chrome** (done). Reply and Quote store the message and show the preview (username, message text, cancel cross) above the field. Send prepends `[ ](permalink) ` and, for a reply outside a direct message to someone else, `@username `, the same string as `chatMessages.send`. A blank field does not send and leaves the preview. `reply.rs` `reply_message`, `main.rs` `begin_reply`, `room.slint` `reply-preview`. The preview text is the message body, not a second flowed chip layout.
10. **Preferences that are saved and then ignored** (done). Clock, hide usernames, hide message avatars, ASCII emoji, collapse media, auto-load images, message view mode, hide flex tab, highlights, auto-away, idle time limit, the room counter, use emojis, and Download / Export my data apply (`i18n.rs` `message_time`, `room.slint` `view-mode` / `hide-usernames` / `hide-avatars` / `emoji-enabled`, `emoji.rs` `convert_ascii`, `gallery.rs` `image_paint`, `flow.rs` `layout_with`, `away.rs`, `group.rs` `room_counter`, `main.rs` `request_data_download`). `useEmojis` off leaves `:shortcode:` and unicode as text and dims the composer emoji icon (`emojiParser`, `messageBox.js` `isEmojiEnable`). The don't-ask box lists `{action, label}`; a click selects one and Remove drops it. Save calls DDP `saveUserPreferences`. Hide room shows Don't ask me again and skips the warning when `hideRoom` is already in the list (`prefs.rs` `dont_ask_list`, `main.rs` `remember_dont_ask`). Save mobile bandwidth follows `oembedImageWidget.js`: it hides images only when `Meteor.Device.isPhone()` is true. This desktop client is not a phone, so the preference does not hide images.
11. **Send-on-Enter modes** (done). `sendOnEnter` (`Accounts_Default_User_Preferences_sendOnEnter`, default `normal`) is read by `compose.rs` `enter_action`. `normal` sends on Enter and inserts a newline on Shift, Ctrl, Alt, or Meta+Enter. `alternative` swaps those. `desktop` follows `normal` because this client is a desktop (`Meteor.Device.isDesktop()`). Enter during an IME preedit still confirms the composition and does not send (`room.slint` returns `reject` while `preedit-text` is set).
12. **Link previews** (done). `message.urls` draws the 0.74.3 URL card (site, title, description, image) when `API_Embed` is on and the sender is not in `API_EmbedDisabledFor`. `collapseMediaByDefault` starts it collapsed. The X is the local `urls.N.collapsed` write from `room.js` `click .collapse-switch` (`ChatMessage` is `new Mongo.Collection(null)`, so there is no DDP method). It shows for the author when `Message_AllowEditing` is on, or for anyone with `edit-message`. A direct image URL (`oembedImageWidget`, `class="gallery-item"`) opens the PhotoSwipe overlay (`gallery.rs` `room_images`, `ImageSource::Url`). Audio (`contentType` `audio/*`) is the `<audio controls>` player (`row_kind` `"audio"`, `record.rs` `toggle_preview`). `oembedFrameWidget` shows the provider, author, and title only when both the label and its URL are set, then the description and the iframe box (`frame_box`: the tag's width and height, HTML default 300×150, compact `266×150`). A click opens that `src`. The HTML is not painted: this client has no web view, and a `javascript:` source is dropped. `oembedVideoWidget` is the host link (the `url` helper: `twitterPlayerStream`, otherwise the page), the title, and `<video controls class="inline-video">` (`video_box`, max 480×270, 150px tall in compact). Play downloads the file and plays its soundtrack; the picture is the first frame (`poster_key`). The chevron writes `urls.N.collapsed` for everyone. `oembedSandstormGrain` is the grain button and a 50px icon. The click is DDP `sandstormOffer(token, descriptor)`. A grain does not collapse. `oembed.rs` `message_previews` / `collapse_update` / `sandstorm_offer_params`, `view.rs` `link_previews`, `room.slint` `LinkPreviewView`.
13. **Read receipts** (done). When `Message_Read_Receipt_Enabled` is on, every message shows the check (`receipt_mark`): blue when `unread` is absent, gray while it is set. The check hides while the row is hovered. Message info is the first menu row when `Message_Read_Receipt_Store_Users` is on and calls DDP `getReadReceipts({ messageId })`. The dialog lists each reader (real name when `UI_Use_Real_Name` is on) and moment `L LTS`. Both settings default off. `receipt.rs`, `main.rs` `open_receipts`, `room.slint`, `widgets.slint` `ReceiptDialog`.
14. **Video message, location, drag-and-drop** (done). Dropping files on the room opens the same upload preview as Computer (`room.js` `dropped .dropzone-overlay`, `dropzone.rs`, `dropfile.rs`). Computer's file input is `multiple`: every chosen file is queued and the last one is previewed first. Send uploads it and opens the next preview. Cancel, an empty file, or a type the whitelist refuses stops the rest (`upload.rs` `queue_picked`). Share location is My location on the `+` menu when `MapView_Enabled` and `MapView_GMapsAPIKey` are set and GeoClue has a fix. Send calls DDP `sendMessage` with `location: { type: "Point", coordinates: [lng, lat] }`. The row is the static map, or the `Shared_Location` link when the key is empty (`location.rs`, `mapview.js`). Video message toggles `VRecDialog` above `.rc-message-box` (`vrecord.css` `setPosition`, including the `width <= 500` inset). Record stays disabled until a camera frame arrives. Record, then stop, writes `video/webm` (VP8 and Opus, the `MediaRecorder` blob). The preview is mirrored; the file is not. Ok enables after that blob exists and calls `fileUpload` as `Video record.webm`. Cancel, Escape, and the menu item again close without uploading. Escape during an IME preedit stays with the composer. No camera leaves record disabled, which is `getUserMedia` failing. The item is listed only when `FileUpload_Enabled`, `Message_VideoRecorderEnabled`, and the whitelist allow `video/webm` or `video/*` (`video.rs`, `vrec.rs`).
15. **Prune and mail-messages** (done). The header kebab opens Prune Messages and Mail Messages. Prune confirms, then calls DDP `cleanRoomHistory` in pages of 2000 with the 0.74.3 filters: newer/older date and time, users, inclusive, exclude pinned, and files only. Discussions are not a filter on 0.74.3. Mail calls DDP `mailMessages` with usernames, comma-joined emails, the subject, the language, and the selected message ids. `crates/zocket-protocol/src/prune.rs`, `crates/zocket-protocol/src/client.rs` `clean_room_history` / `mail_messages`, `crates/zocket-ui/src/main.rs`, `crates/zocket-ui/src/view.rs`, `crates/zocket-ui/ui/mail-prune.slint`.
16. **Snippets, auto-translate, WebDAV, KaTeX, action links** (partial). Action links, snippets, auto-translate, and WebDAV are done. The header shows `snippeted-messages` when `Message_AllowSnippeting` is on, and `autotranslate` when `AutoTranslate_Enabled` is on and the user has `auto-translate` (`group.rs` `header_actions`). The snippet list subscribes to `snippetedMessages` at 50 and draws the loading dots while that page is full; `snippetedMessages.js` has no scroll handler, so this client does not raise that limit (`history.rs` `snippet_shows_more`). KaTeX delimiters follow `Katex.find_latex` and a feasible expression is Unicode (`katex.rs`). Full KaTeX HTML is not drawn. WebDAV is the `+` menu (`webdav.rs` `plus_entries`), Save to WebDAV, and the Integrations account page.
17. **E2E and WebRTC** (partial). OTR for DMs is implemented. The members list matches `membersList.js`: online users first, a 100-row window (`Show more` adds 100), the UTC offset, the ignored label, the row menu, and `UI_Click_Direct_Message`. A broadcast room hides Members unless `view-broadcast-member-list` is granted. Jitsi (`video`, order 12) confirms `Start_video_call`, calls `jitsi:updateTimeout` every 10 seconds, and opens the meet URL in the system browser (there is no `JitsiMeetExternalAPI` web view). BigBlueButton (`bbb_video`) is Start / Join / End; Join calls `bbbJoin` and opens that URL, and a live call moves the button to the front with the red dot. WebRTC peer-call buttons, E2E, and Livestream stay missing.
18. **External login** (partial). Password, register, forgot password, and TOTP are in. LDAP (`LDAP_Enable` → `loginWithLDAP`), Crowd (`CROWD_Enable` → `loginWithCrowd`; Crowd wins when both are on), and token login are in. `/login-token/:token` posts `{loginToken}`. `?resumeToken=` posts `{resume}` (`loginViaQuery.js`). `/home?saml_idp_credentialToken=` posts `{saml: true, credentialToken}` (`router.js`). The form callback follows `form.js`: empty user is `Invalid_email`, empty password is `Invalid_pass`, `no-valid-email` opens email verification (`sendConfirmationEmail`), `error-user-is-not-activated` shows `Wait_activation_warning`, and any other failure shows `User_not_found_or_incorrect_password`. TOTP still wraps password login only. The SAML button, OAuth, CAS, iframe, and Blockstack stay missing: each one opens a browser popup or an embedded page (`loginWithSaml` → `/_saml/authorize`, `OAuth.launchLogin`, `loginWithCas` → `/_cas/`, `Accounts_iframe_url`, `redirectToSignIn`), and this client has no browser surface for that.
19. **Admin writes** (partial). Info, user list, room list, and settings are in. User invite (`sendInvitationEmail`), add and edit (`insertOrUpdateUser`, including a new password and `requirePasswordChange`), delete (`deleteUser`), activate and deactivate (`setUserActiveStatus`), and set or remove admin (`setAdminStatus`) are in. A room row opens room info. Name, topic, type, archive, and read-only save one field at a time (`saveRoomSettings`, `archiveRoom`, `unarchiveRoom`). A default channel confirms before its type changes. Make default sends `saveRoomSettings` `default` as `"true"` or `"false"`. Delete confirms, then calls `eraseRoom`. Custom emoji is in. The nav item is `Custom_Emoji` when `manage-emoji` is granted. The list subscribes to `fullEmojiData` with an empty filter and a 50-row window (`Load more` adds 50). Search filters that window on name or alias. A row opens info. Add and edit save with `insertOrUpdateEmoji`. A new image is required on create, the type must be `image/*`, and the bytes go to `uploadEmojiCustom` as a binary string. Delete confirms, then calls `deleteEmojiCustom`. Custom sounds is in. The nav item is `Custom_Sounds` when `manage-sounds` is granted, and it sits before custom emoji. The list subscribes to `customSounds` with an empty filter and a 50-row window (`Load more` adds 50). Search filters that window on name. A row opens info. The play icon requests `GET /custom-sounds/{id}.{extension}?_dc=0` and plays the file. Add and edit save with `insertOrUpdateSound`. A new file is required on create. The type must match `audio/mp3`, `audio/mpeg`, or `audio/x-mpeg` (`audio/mpeg3` and `audio/x-mpeg-3` pass). The bytes go to `uploadCustomSound` as a binary string after the saved id is written onto the sound. Delete confirms, then calls `deleteCustomSound`. A settings group edits in place. Save calls `saveSettings` with the changed rows (`admin_pages.rs`). Cancel drops the drafts. Reset writes `packageValue`. Permissions is the role grid when `access-permissions` is granted. A checkbox calls `authorization:addPermissionToRole` or `authorization:removeRoleFromPermission`. New and edit call `authorization:saveRole`. Delete calls `authorization:deleteRole` unless the role is protected. Users in a global role come from `usersInRole`. Integrations lists the `integrations` publication when `manage-integrations` or `manage-own-integrations` is granted. New, edit, and delete call the incoming and outgoing add, update, and delete methods. Outgoing History is the header button on a saved outgoing webhook (`showHistoryButton`). The list subscribes to `integrationHistory` with the id and a 25-row window. Scrolling that list to the bottom, or Load more on a full page, adds 25. Rows start collapsed. Expand shows status, `L LTS` and `L HH:mm:ss:SSSS`, the event, the step, and each JSON field that is present. Replay calls `replayOutgoingIntegration`. Clear History calls `clearIntegrationHistory` and toasts `Integration_History_Cleared`. A missing integration, or one this user cannot manage, toasts `No_integration_found` and returns to the list. The Zapier embed stays out: it is the external script `https://zapier.com/apps/embed/widget.js` and this client has no web view. Mailer calls `Mailer.sendMail` when `access-mailer` is granted, after a from address and `[unsubscribe]` are present. View logs subscribes to `stdout` when `view-logs` is granted. OAuth apps, apps, cloud, and import are not.
20. **Livechat agent console** (partial). The sidebar Livechat section lists open `t: l` rooms and the agent switch calls `livechat:changeLivechatStatus`. A livechat room header uses the livechat icon and `roomName`, and Visitor info is the first header button. The options menu Livechat item (`Livechat_enabled` and `view-livechat-manager`) opens the manager sidebar. Current chats filters `livechat:rooms`, loads 20 more, opens a room, and deletes a closed room. Visitor info shows the card, edit (`livechat:saveInfo`), close (`livechat:closeRoom`), forward (`livechat:transfer`), return to the queue, custom fields, and navigation history. A closed livechat room cannot send. The queue and past chats are in. The other manager screens are still missing.
21. **Window title / favico unread** (done). `client/startup/unread.js` sets `Session.unread` from open subscriptions that do not hide unread: the summed `unread`, `999+` above 999, `•` when an alert remains and the sum is 0, or `''`. The window title is `Site_Name`, or `(${ unread }) ${ Site_Name }`. Favico (position `up`, animation `none`) paints that text on the top of the window icon: `#ac1b1b` when the value is a number, `#3d8a3a` for `•` and `999+`. Mentions do not add to this total. `notify.rs` `session_unread`, `badge.rs` `window_icon`, `present.rs`, and `Site_Name` on the public settings query.
22. **Room info markdown, broadcast label, global search** (done). Announcement and topic in room info are `RocketChatMarkdown` (`Markdown.parse`: `*bold*`, links). Description stays plain text. A broadcast room shows `Broadcast_channel` in bold and `Broadcast_channel_Description`. When `hasPurge` is true the panel shows the red retention warning (`RetentionPolicy_RoomWarning` and the files-only / unpinned variants). The time is moment `humanize` after the 0.74.3 thresholds (`d` 31, `M` 12). `room_edit.rs` `purge_notice` / `purge_timeout`, `app.slint` `RoomInfoPanel`. Search shows Global search when the provider's `GlobalSearchEnabled` is on. The box starts checked (`searchAll` true) and a click searches again with the new flag, resetting `limit` to `PageSize`. Scrolling the result list to the bottom adds that page size while the page is full. The loading dots show while the call is in flight. `view.rs` `room_info` / `is_broadcast`, `markdown.rs`, `history.rs` `search_setup` / `next_search_limit`, `app.slint` `SearchPanel`.
23. **Custom emoji and avatar live updates** (done). `stream-notify-logged` `updateEmojiCustom` and `deleteEmojiCustom` update the emoji list and drop the cached image so the next fetch loads the file. `updateAvatar` drops that username's picture and downloads `/avatar/:username` again. `emoji.rs` `apply_emoji_change`, `ddp.rs` `parse_frame`, `client.rs` subscribe, `main.rs` `poll`.
24. **Composer formatting keys** (done). The toolbar follows `markdownButtons` for `Markdown_Parser` (`original` uses `*bold*`, `_italic_`, `~strike~`, `` `code` ``; `marked` uses `**` and `~~`). A click wraps the selection, and the same button again removes those markers. On macOS, Ctrl or Command+B / I does the same (`messageBox.js` only binds that shortcut when `navigator.platform` contains `Mac`). Alt+Up moves the caret to the start and Alt+Down to the end; at either end the edit step still runs, then the caret is placed there. The KaTeX item opens the function-support page when KaTeX is enabled. `compose.rs` `apply_markdown`, `editmsg.rs` `arrow`. Message bodies render the native KaTeX subset in the Files table. Full KaTeX HTML is not drawn.
25. **Composer leftovers** (done). `+:shortcode` calls DDP `setReaction` on the newest loaded message when `emoji.list` has that exact `:shortcode:` (`chatMessages.send`). A reply permalink, an unknown name, and a room with no messages stay text or stay in the field. `compose.rs` `plus_reaction`, `emoji.rs` `in_emoji_list`, `ddp.rs` `set_reaction_params`. Each room keeps its composer under `messagebox_${rid}`. Opening the room puts that text back. An empty field removes the key. Logout drops every `messagebox_` key (`logout.rs` `store_messagebox`, `main.rs` `restore_composer_draft`). A letter, digit, Backspace, or Delete focuses the composer when no field is focused and does not insert that key (`main.js` keydown, `shortcut.rs` `type_to_focus`). Ctrl or Command does not. A focused field, the photo viewer, a read-only room, and an IME preedit keep the key.
26. **Account notification sounds and the desktop permission button** (done). While `Notification.permission` is `default`, the row shows `Desktop_Notifications_Not_Enabled` and Enable desktop notifications. That click is `getDesktopPermission`: Allow stores `granted` and the Test button appears; Block stores `denied` and the button hides. Toasts wait for `granted`. New room sound is None, `Door (Default)`, then `CustomSounds.getList` (beep, chelle, ding, droplet, highbell, seasons, plus `listCustomSounds`). New message sound is None, `Chime (Default)`, then the same list. Changing either plays that `<audio>`. The room Sound menu is None, Default (`0`), then the assets. Save is `saveAudioNotificationValue`. A notification plays the room id, or `newMessageNotification` when the value is `0`, from `/sounds/{id}.mp3` or `/custom-sounds/{id}.{ext}`. `audio_assets.rs`, `prefs.rs`, `present.rs` `play_named`.
27. **Who reacted, broadcast reply, quote block** (done). Hovering a reaction waits 300ms and shows the `.people` line: the first 15 names (`You` for the viewer, `@user` otherwise), `and` before the last name, or `And_more` past 15, then `Reacted with` and the `:emoji:` key (`reaction.rs` `reaction_tip`, `room.slint` `ReactionTip`). A broadcast room shows Reply on someone else's normal message. The click opens their direct message (`createDirectMessage` when there is none) and quotes the message without `@username` (`reply.rs` `show_broadcast_reply`, `main.rs` `reply_broadcast`). A quote attachment is the `messageAttachment` block: author, time (`formatTime` today, `formatDateAndTime` otherwise), markdown text, and nested attachments. The time follows `message_link` (`quote.rs` `parse_message_link`). The open room scrolls or calls `loadSurroundingMessages`. Another subscribed room opens first.
28. **Tokenpass on create** (done). When `API_Tokenpass_URL` is set, the create form shows Token Controlled Access. The switch is disabled on a public channel. Checked and private, the Tokenpass field asks for all or any token, a token name, and a minimum balance. Add is enabled when both fields have a length. It stores `{token, balance}` and replaces the same name. Create stays disabled until at least one token is added. Closing the fieldset (the switch off, or the channel made public) drops the list and resets Require all tokens, the same as Blaze destroying `Template.tokenpass`. The call is `createPrivateGroup` with `extraData.tokenpass` `{require, tokens}`. A public channel and an unchecked switch omit `tokenpass`. The name field is still not rewritten during an IME preedit. `directory.rs` `tokenpass_rule` / `create_room_params`, `pages.slint` `CreateChannelPage`, `main.rs` `create_submit`.
29. **Attachment collapse and PDF page** (done). The chevron beside a titled attachment is `room.js` `click .collapse-switch`. `data-collapsed` is `messageAttachment.js` `collapsed` (the field when it is set, otherwise false). The click writes `attachments.<index>.collapsed` on the local message, and `urls.<index>.collapsed` when `urls` is present. `icon-right-dir` is the collapsed chevron and `icon-down-dir` is the open one. Images and audio still follow `mediaCollapsed` (`collapseMediaByDefault` when the field is unset). A PDF attachment (`type` `file`, `title_link` ending in `.pdf`, message `file.type` `application/pdf`) draws page 1 at pdf.js scale 0.5 (`pdftoppm -r 36`; this client has no pdf.js canvas) while that attachment is not collapsed. The loading icon shows until the page is ready. A file that will not render stays the title and download. Inline `<video controls class="inline-video">` is the same player as a video link preview when `video_url` is set and `mediaCollapsed` is false. The title and download stay. Slint has no video surface, so the picture is the first frame while the soundtrack plays. `upload.rs` `apply_collapse_switch` / `pdf_canvas_link` / `render_pdf_first_page` / `attachment_video_url`, `room.slint` `AttachmentView`.
30. **Keep several rooms open** (done). `RoomManager` keeps at most `rc-maxRoomsOpen` rooms (default 5; `parseInt` of the stored value, and `0` or a blank value stays 5). The key is `servers.json` `rc-maxRoomsOpen`, the same string as `localStorage`. Opening a room that is not ready yet does not close another. Opening one that is already ready sorts by last seen, newest first, and closes the rest. Each open room keeps `stream-room-messages`, `deleteMessage`, and `deleteMessageBulk`. Typing stays on the room on screen. A room still open is shown again without `loadHistory`, and the scroll comes back (`roomExit`: the bottom is `10e10`, otherwise the list offset). A `t: command` stream row is not inserted. After the socket reconnects, `loadMissedMessages` runs for every room still open. Logout closes them. Shell Reload still refetches the room on screen. `rooms_open.rs` `RoomSlots` / `plan_stream_sync`, `kept.rs`, `main.rs` `open_room` / `park_room`.
31. **Shell menu, server strip, and About** (done). The menu is Rocket.Chat.Electron 2.17.11 `src/scripts/menus.js`. Zoom follows the Electron 7 roles: `zoomLevel` steps of 0.5 and factor `1.2^level`, clamped near 25% and 500%, applied as the window scale on top of the monitor scale. Back and Forward walk the rooms opened on this server (`shell.rs` `RoomTrail`; `""` is home), which is what `webview.goBack` recorded. Accelerators still run when the menu bar is hidden, and they do not run during an IME preedit. Reload refetches the open room. Reload ignoring cache drops image, avatar, and sound caches first. Clear trusted certificates does that reload and reports an empty store: this client has no webview, so it never shows the `certificate-error` trust prompt. DevTools says there is no web view. Help opens the 2.17.11 URLs. Reset app data confirms with the 2.17.11 strings, deletes `servers.json`, `token.key`, and `emoji.json`, and returns to add-server. Undo, redo, and cut stay on the focused field's Ctrl+Z / Ctrl+Y / Ctrl+X. Select all selects the composer unless another field is focused. The server strip drag reorders the saved hosts (`hosts.rs` `reorder`, Electron `servers-sorted`). Ctrl+1 through Ctrl+8 select the first eight. The About card is the 2.17.11 dialog. There is no electron-updater feed, so Check for Updates shows `No updates are available.` and the startup checkbox is only remembered. The Language preference lists every `packages/rocketchat-i18n` file from 0.74.3 and applies that catalog, with English filling gaps. Message clocks and the shell menu stay on the English formatter except Japanese.

## Login, session, and shell

| Feature | RC source | zocket | Call | Test | Status |
| --- | --- | --- | --- | --- | --- |
| Password login | `packages/rocketchat-ui-login/client/login/form.js` `loginWithPassword` | `main.rs` `start_session`. Empty user is `Invalid_email` and empty password is `Invalid_pass`. `no-valid-email` opens email verification (`sendConfirmationEmail`). `error-user-is-not-activated` shows `Wait_activation_warning`. Any other failure shows `User_not_found_or_incorrect_password` | REST `POST /api/v1/login`, then DDP `login` `{resume}` | `external_login.rs` | done |
| TOTP prompt after `totp-required` | `packages/rocketchat-2fa/client/TOTPPassword.js` | `main.rs` `login-totp` | REST login `code` | `totp.rs` parse | done |
| Register | `form.js` register path, `users.register` | `main.rs` `register` | REST `POST /api/v1/users.register` | no | done |
| Forgot password | `form.js`, `users.forgotPassword` | `main.rs` `forgot` | REST `POST /api/v1/users.forgotPassword` | no | done |
| Resume sealed token | Meteor `{resume}` | `hosts.rs` sealed blob, `begin_resume` | DDP `login` `{resume}` | `hosts.rs` | done |
| Logout | `sidebarHeader.js` `Meteor.logout` then `logoutCleanUp` | `popover_action` `"logout"` | DDP `logout`, then `logoutCleanUp` | `logout.rs` | done |
| Login language button | `login/footer.html` `js-switch-language` | `LoginScreen` footer button | local | `i18n.rs` | done |
| LDAP login | `form.js` `loginWithLDAP` when `LDAP_Enable` | `external_login.rs` `login_request`, `client.rs` `login_for_form`. Failures use the same `form.js` callback as password login (`login_outcome`) | REST `POST /api/v1/login` `{ldap, username, ldapPass, ldapOptions}` | `external_login.rs` | done |
| Crowd login | `form.js` `loginWithCrowd` when `CROWD_Enable` | `external_login.rs` `login_kind` (Crowd overwrites LDAP). Failures use the same `form.js` callback as password login | REST `POST /api/v1/login` `{crowd, username, crowdPassword}` | `external_login.rs` | done |
| OAuth buttons | `login/services.js` | No button. `Meteor.loginWith*` is `OAuth.launchLogin`, a same-origin popup this client has no browser surface for | Meteor OAuth | no | missing |
| SAML | `client/routes/router.js` `/home` `saml_idp_credentialToken`; `saml_client.js` `loginWithSaml` | Connect on `/home?saml_idp_credentialToken=` posts `{saml: true, credentialToken}`. The button stays missing: `loginWithSaml` opens a popup on `/_saml/authorize/...` | REST `POST /api/v1/login` `{saml, credentialToken}` | `external_login.rs` | partial |
| CAS | `packages/rocketchat-cas` `cas_client.js` | No button. `loginWithCas` opens a popup on `CAS_login_url` and then posts `{cas: {credentialToken}}`. No browser surface | `/_cas/` | no | missing |
| iframe login | `packages/rocketchat-iframe-login` | No iframe. `tryLogin` is a credentialed request to `Accounts_Iframe_api_url`, then the page at `Accounts_iframe_url`. No browser surface | `iframe` | no | missing |
| Token login | `login_token_client.js` `/login-token/:token`; `client/startup/loginViaQuery.js` `resumeToken` | add-server Connect and the login server field. The path posts `{loginToken}`. `?resumeToken=` posts `{resume}` | REST `POST /api/v1/login` | `external_login.rs` | done |
| Blockstack | `packages/rocketchat-blockstack` | No button. `loginWithBlockstack` redirects to blockstack.org, and `/_blockstack/validate` needs the Blockstack SDK `userData` | `blockstack` | no | missing |
| Add server / `GET /api/info` | Electron `validateHost`; web client has no server field | `host.rs` `info_request` | `GET /api/info` | `host.rs` | done |
| Menu bar (Electron 2.17.11) | Rocket.Chat.Electron 2.17.11 `src/scripts/menus.js` (not in the 0.74.3 tree) | `app.slint` MenuBar, `shell.rs`. Accelerators run with the bar hidden. Zoom, back, forward, reload, help links, and reset app data do the native job. Undo, redo, and cut stay on the field keys so an IME preedit is not taken | local | `shell.rs` | done |
| DevTools, back, forward, certificates, zoom | Electron `menus.js` `go-back`, `zoomLevel`, `certificates.js` | Back and Forward walk room history. Zoom is `1.2^level` on the window scale. Clear trusted certificates reloads and reports an empty store. DevTools has no web view to open | local | `shell.rs` | done |
| Server strip and Ctrl+1..8 | Electron `sidebar.js` | Drag reorders saved servers. Ctrl+1..8 selects the first eight, including while a field is focused, and not during an IME preedit. Right-click reloads or removes. DevTools on that menu says there is no web view | local | `shell.rs`, `hosts.rs` | done |
| About dialog | Electron `aboutDialog.js` | 400px card: logo, version, Check for Updates, startup checkbox, copyright, AboutSlint. No update feed, so the check shows `No updates are available.` The checkbox is saved and a start check does not open the dialog | local | `i18n.rs` | done |
| Tray Show/Hide and Quit | Electron `tray.js`; badge from `client/startup/unread.js` | `present.rs`, `ZocketTray` | local | no | done |
| Taskbar overlay badge | Electron; count from `unread.js` | `taskbar.rs` | local | no | done |
| Window title / favico unread | `client/startup/unread.js` `Favico`, `Session.set('unread')` | `present.rs` title and window icon | local | `notify.rs` `session_unread`, `badge.rs` | done |

## Sidebar and directory

| Feature | RC source | zocket | Call | Test | Status |
| --- | --- | --- | --- | --- | --- |
| Room groups (favorites, channels, groups, DMs) | `roomList.js`, `defaultRoomTypes` | `group.rs` `sidebar` | `subscriptions.get` / `rooms.get` | `group.rs` | done |
| Sort alphabetical / activity | `sortlist.html`, `saveUserPreferences` | `popover_action` `sort-*` | REST `users.setPreferences` | `group.rs` | done |
| Group by type, favorites, unread on top | `sortlist.html` | `popover_action` `group-*`, `unread-on-top` | REST `users.setPreferences` | `group.rs` | done |
| View mode extended / medium / condensed | `sidebarHeader.js` | `popover_action` `view-*` | REST `users.setPreferences` | no | done |
| Hide avatars (sidebar) | `sidebarHeader.js` `sidebarHideAvatar` | `hide-avatars` | REST `users.setPreferences` | no | done |
| Toolbar search opens spotlight | `toolbar.js` `toolbarSearch` | `main.rs` `open_spotlight`, result list over the rooms | DDP `spotlight` | `spotlight.rs` | done |
| Directory | `views/app/directory.js` `browseChannels` | `open_directory` | DDP `browseChannels` | no | done |
| Create channel / private group | `createChannel.js` | `open_create` | DDP `createChannel` / `createPrivateGroup`, `roomNameExists` | `directory.rs` params | done |
| Create DM from directory | `createDirectMessage` | `open_person` | DDP `createDirectMessage` | no | done |
| Join a public room from directory | `joinRoom` | `open_listed_channel` | DDP `getRoomByTypeAndName`, `joinRoom` | no | done |
| Tokenpass on create | `createChannel.html` `tokenpass` | `CreateChannelPage` when `API_Tokenpass_URL` is set. The switch is disabled on a public channel. Add stores `{token, balance}`. Create stays disabled until one token is added. Closing the fieldset drops the list | DDP `createPrivateGroup` `extraData.tokenpass` `{require, tokens}` | `directory.rs` | done |
| Sidebar room menu: hide | `sidebarItem.js` id `hide` | `sidebar.slint` menu, `main.rs` `start_hide` | DDP `hideRoom` | `group.rs` | done |
| Sidebar room menu: mark read | `popover.js` id `read` | `main.rs` `run_room_menu` | DDP `readMessages` | `group.rs` | done |
| Sidebar room menu: mark unread | `popover.js` id `unread` | `main.rs` `run_room_menu` | DDP `unreadMessages` | `group.rs` | done |
| Sidebar room menu: favorite | `popover.js` id `favorite` | `main.rs` `run_room_menu` | DDP `toggleFavorite` | `group.rs` | done |
| Sidebar room menu: leave | `sidebarItem.js` id `leave` | `main.rs` `start_leave` | DDP `leaveRoom` | `group.rs` | done |
| Header favorite star | room header, `toggleFavorite` | `on_favorite` | DDP `toggleFavorite` | no | done |
| User menu: status, account, logout | `sidebarHeader.js` | `open_popover` `"user"` | see Presence and Account | no | done |
| Options menu: Administration | `sidebarHeader.js` | `popover_action` `"administration"` | — | no | done |
| Options menu: other AccountBox items | `AccountBox.getItems` (livechat) | Livechat, then Administration. Livechat shows when `Livechat_enabled` and `view-livechat-manager`, and the options button shows for that item alone. The click opens the manager sidebar | — | `livechat.rs` | done |

## Room header and flex tabs

Header buttons follow `RocketChat.TabBar` order. The first four stay on the bar (`TabBar.size` 4); the rest are in the kebab. `group.rs` `header_actions`.

| Feature | RC source | zocket | Call | Test | Status |
| --- | --- | --- | --- | --- | --- |
| Room info panel | `channel-settings` `channelSettings.html` | `flex` `"channel-settings"`. The retention warning (`hasPurge`) is the red banner under the topic | room document already loaded | `room_edit.rs` | done |
| Room info: description, announcement, topic | `channelSettingsInfo` (announcement and topic are markdown) | `room_info`: description plain, announcement and topic `RocketChatMarkdown` | — | `markdown.rs` | done |
| Room info: edit | `channelSettings.js` `saveRoomSettings` | `view.rs` `begin_room_edit`, `main.rs` `save_room_edit` | DDP `saveRoomSettings` per changed field | `room_edit.rs` | done |
| Fields inside edit: name, topic, announcement, description | `channelSettings.html` | `room-edit.slint` `RoomEditFields` | `saveRoomSettings` `roomName`, `roomTopic`, `roomAnnouncement`, `roomDescription` | `room_edit.rs` | done |
| Private / read-only / react-when-read-only | `channelSettings.html` `t`, `ro`, `reactWhenReadOnly` | double switches, gated by `create-c` / `create-p`, `set-readonly`, `set-react-when-readonly` | `saveRoomSettings` `roomType`, `readOnly`, `reactWhenReadOnly` | `room_edit.rs` | done |
| Archive / unarchive | `channelSettings.html` `archived` | archived switch confirms, then archives | DDP `archiveRoom` / `unarchiveRoom` | `room_edit.rs` | done |
| Encrypted switch | `channelSettings.html` `encrypted` | edit switch when the room type allows it (`E2E_Enable` for groups and DMs) | `saveRoomSettings` `encrypted` | `room_edit.rs` | done |
| Join code | `channelSettings.html` `joinCode` | Password field; `*****` until it is changed | `saveRoomSettings` `joinCode` | `room_edit.rs` | done |
| Retention override | `channelSettings.html` retention fields | prune section when `RetentionPolicy_Enabled` and `edit-room-retention-policy` | `saveRoomSettings` `retentionEnabled`, `retentionOverrideGlobal`, `retentionMaxAge`, `retentionExcludePinned`, `retentionFilesOnly` | `room_edit.rs` | done |
| Broadcast label | `channelSettingsInfo` | `RoomInfoPanel` when `room.broadcast` | — | `view.rs` `is_broadcast` | done |
| Hide room | `ChannelActions.js` `hideRoom` | `room_action` `"hide"` | DDP `hideRoom` | no | done |
| Leave room | `leaveRoom` | `room_action` `"leave"` | DDP `leaveRoom` | no | done |
| Delete room | `eraseRoom` | `room_action` `"delete"` | DDP `eraseRoom` | no | done |
| Search messages | `packages/rocketchat-search` `RocketSearch` | `load_flex` `"rocket-search"`; the result menu jumps. Scrolling the list to the bottom adds `PageSize` to `limit` while the page is full. The dots show while the call is in flight | DDP `rocketchatSearch.getProvider`, `rocketchatSearch.search`, `loadSurroundingMessages` | `history.rs` | done |
| Global search checkbox | `result.js` `#global-search` | `SearchPanel` when `GlobalSearchEnabled` is on. Starts checked | `rocketchatSearch.search` `searchAll` | `history.rs` | done |
| User info (DM header) | `defaultTabBars.js` `user-info` | `open_flex` `"user-info"` | `fullUserData` / `users.info` | `presence.rs` | done |
| Members list | `membersList.js` `getUsersOfRoom` | `load_flex` `"members-list"`. Online users first, then the name. The counter's online number is who is in `activeUsers`. Show more keeps 100 and adds 100. A regex filters username or name; an invalid pattern shows everyone. The row shows `(Ignored)` and `(UTC ±offset)` when that offset differs from the viewer's. The menu is `getActions`. A click opens the profile, or `createDirectMessage` when `UI_Click_Direct_Message` is on. A broadcast room hides the button without `view-broadcast-member-list` | DDP `getUsersOfRoom` | `members.rs` | done |
| Online / all filter and counter | `membersList.js` | `on_flex_filter` | `getUsersOfRoom` | no | done |
| Add users | `inviteUsers` `addUsersToRoom` | `room-edit.slint` `InvitePanel`, `main.rs` `invite_add` | DDP `addUsersToRoom`, publication `userAutocomplete` | `room_edit.rs` | done |
| Files list | `uploadedFilesList.js` | `load_flex` `"uploaded-files-list"` | publication `roomFilesWithSearchText` | no | done |
| Mentions | `mentionsFlexTab.js` | `load_flex` `"mentions"`. The menu jumps. Scrolling the list to the bottom adds 50 to the publication limit while the page is full. The loading dots stay up until a short page | publication `mentionedMessages`, DDP `loadSurroundingMessages` | `history.rs` | done |
| Starred | `message-star` tab | `load_flex` `"starred-messages"`. The menu jumps. Scrolling the list to the bottom adds 50 while the page is full. Starred's own handler omits the `hasMore` check; a short page has already hidden the dots, so this client stops there too | publication `starredMessages`, DDP `loadSurroundingMessages` | `history.rs` | done |
| Pinned | `message-pin` tab | `load_flex` `"pinned-messages"`. The menu jumps. Scrolling the list to the bottom adds 50 to the publication limit while the page is full. The loading dots stay up until a short page | publication `pinnedMessages`, DDP `loadSurroundingMessages` | `history.rs` | done |
| Jump to message from those lists | `getSurroundingMessages` | `main.rs` `jump_to_message`, `room.slint` highlight | DDP `loadSurroundingMessages` | `history.rs` | done |
| Keyboard shortcut list | `keyboardShortcuts.html` | `flex` `"keyboard-shortcut-list"` | local | no | done |
| Notifications | `push-notifications/client/tabBar.js` | `paint_alerts`, `save_alerts` | DDP `saveNotificationSettings` and the duration/audio methods | `notify.rs` | done |
| OTR (DMs, when enabled) | `packages/rocketchat-otr/client` | `otr.rs` start / refresh / end | `stream-notify-user` `otr`, DDP `sendMessage` `t:otr` | `otr.rs` | done |
| Mail messages | `channel-settings-mail-messages` | `mail-prune.slint` `MailPanel`. The tab lists the messages loaded in the room; a click toggles that id. Send calls the mailer | DDP `mailMessages` | `prune.rs` | done |
| Prune messages | `rocketchat-ui-clean-history` `cleanRoomHistory` | `mail-prune.slint` `PrunePanel`. Date range, users, inclusive, exclude pinned, files only. No discussions filter (not in 0.74.3) | DDP `cleanRoomHistory` | `prune.rs` | done |
| Snippets tab | `message-snippet` `tabBar.js` | `header_actions` `snippeted-messages` when `Message_AllowSnippeting` is on. The list is `snippetedMessages` at 50. A full page keeps the loading dots. No scroll handler | publication `snippetedMessages` | `group.rs`, `history.rs` | done |
| Auto-translate tab | `autotranslate/client/lib/tabBar.js` | `header_actions` `autotranslate` when `AutoTranslate_Enabled` is on and the user has `auto-translate`. The switch saves immediately. The language row edits, then Save | DDP `autoTranslate.saveSettings`, `autoTranslate.getSupportedLanguages` | `group.rs`, `translate.rs` | done |
| Livestream | `rocketchat-livestream/client/tabBar.js` | — | — | no | missing |
| Jitsi / video | `rocketchat-videobridge/client/tabBar.js` `video` | Header button when `Jitsi_Enabled` (channels only with `Jitsi_Enable_Channels`). Confirm, then `jitsi:updateTimeout` every 10s while the tab is open. The meet URL opens in the system browser. `Jitsi_Open_New_Window` shows `Opened_in_a_new_window`; otherwise the tab shows the URL. `joinJitsiCall` still opens this tab while `jitsiTimeout` is in the future. The button tints while that timeout is open | DDP `jitsi:updateTimeout` | `conference.rs` | done |
| BigBlueButton | `rocketchat-videobridge/client/tabBar.js` `bbb_video` | Header button from `bigbluebutton_enable_d` / `_p` / `_c`. A live call (`streamingOptions.type == "call"`) is first on the bar with the red dot. Start or Join calls `bbbJoin` and opens the URL. End calls `bbbEnd`. Direct rooms can always start; other rooms need `call-management` | DDP `bbbJoin`, `bbbEnd` | `conference.rs` | done |

## Composer, popups, and shortcuts

| Feature | RC source | zocket | Call | Test | Status |
| --- | --- | --- | --- | --- | --- |
| Enter sends | `chatMessages.js` `keydown` | `compose.rs` `enter_action` | REST `POST /api/v1/chat.sendMessage` | `compose.rs` | done |
| Shift+Enter newline | same | `enter_action` | — | `compose.rs` | done |
| Enter behavior preference | `chatMessages.js` `keydown` `sendOnEnter` | `compose.rs` `enter_action` | — | `compose.rs` | done |
| IME: Enter confirms preedit | `messageBox` | `compose.rs` `ConfirmComposition` | — | `compose.rs` | done |
| Escape leaves edit | `chatMessages.js` `keydown` 27 | `escape_edit` | — | `editmsg.rs` | done |
| Up at caret start edits last own message | `toPrevMessage` | `begin_edit` | — | `editmsg.rs` | done |
| Down walks to a newer own message | `toNextMessage` | edit stepping | — | `editmsg.rs` | done |
| Alt+Up / Alt+Down jump to field ends | `keydown` `altKey` | `editmsg.rs` `arrow`. Alt+Up goes to offset 0 and Alt+Down to the end. At 0 or the end the edit step still runs, then the caret is placed there. Shift, a preedit, and an open popup keep the key | — | `editmsg.rs` | done |
| Ctrl+B bold, Ctrl+I italic | `messageBox.js` `command` `b` / `i` | `compose.rs` `format_shortcut`. macOS Ctrl or Command+B / I runs the toolbar pattern. Linux and Windows pass the key through (`isMacOS`) | — | `compose.rs` | done |
| Formatting toolbar | `messageBox.js` `markdownButtons` | `compose.rs` `apply_markdown`. `original` uses one marker; `marked` uses two for bold and strike. A selection is wrapped or unwrapped. Hidden when `Message_ShowFormattingTips` is off. The KaTeX item opens the docs link | local | `compose.rs` | done |
| `+:shortcode` reacts to the last message | `chatMessages.send` | `compose.rs` `plus_reaction`. `emoji.list` match calls `setReaction` on the newest loaded message and clears the field. A reply prefix, an unknown shortcode, or no loaded message does not | DDP `setReaction` | `compose.rs`, `emoji.rs`, `ddp.rs` | done |
| Per-room composer draft | `saveTextMessageBox` `localStorage` `messagebox_` | `logout.rs` `store_messagebox`. `messagebox_${rid}` is restored when the room opens. Empty removes the key. Logout drops them | — | `logout.rs` | done |
| Type-to-focus when no field is focused | `rocketchat-ui-master/client/main.js` | `shortcut.rs` `type_to_focus`. Backspace, Delete, `0`-`9`, and `A`-`Z` focus the composer and do not insert the key. Ctrl, Command, a focused field, the photo viewer, a read-only room, and an IME preedit do not | — | `shortcut.rs` | done |
| Ctrl+P / Ctrl+K spotlight | `main.js` `toolbarSearch.show` | `shortcut.rs` `app_shortcut`, opens the sidebar field | DDP `spotlight` | `shortcut.rs` | done |
| Shift+Esc mark all read | `main.js` `readMessages` for every open sub | Shift+Esc and Ctrl+Esc confirm, then `readMessages` | DDP `readMessages` | `notify.rs`, `shortcut.rs` | done |
| Emoji button and picker | `EmojiPicker.js` | `emoji.rs`, `emoji-picker.slint` | local emojione | `emoji.rs` | done |
| Skin tone and recent emoji | `EmojiPicker` | picker | local | `emoji.rs` | done |
| `@` people popup | `messagePopupConfig.js` `popupUserConfig` | `popup.rs` `suggestions` | DDP `spotlight` `{users:true}` | `popup.rs`, `spotlight.rs` | done |
| `#` channel popup | `popupChannelConfig` | `subscribed_channels` | DDP `spotlight` `{rooms:true}` | `popup.rs` | done |
| `:` emoji popup | `popupEmojiConfig` | `popup.rs` after two characters | local + custom list | `popup.rs` | done |
| `/` command popup | `popupSlashCommandsConfig`, `commands.list` | `popup.rs` name, params, description | REST `GET commands.list` | `popup.rs`, `slash.rs` | done |
| `/archive` | `slashcommands-archiveroom/client/client.js` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/unarchive` | `slashcommands-unarchiveroom` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/join` | `slashcommands-join` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/leave`, `/part` | `slashcommands-leave` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/hide`, `/open` | `slashcommands-hide`, `slashcommands-open` (`clientOnly`) | `/hide` calls `slashCommand`; `/open` opens the room | DDP `slashCommand`, client `/open` | `popup.rs` | done |
| `/invite` | `slashcommands-invite` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/invite-all-to`, `/invite-all-from` | `slashcommands-inviteall` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/kick` | `slashcommands-kick` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/mute`, `/unmute` | `slashcommands-mute` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/msg` | `slashcommands-msg` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/topic` | `slashcommands-topic` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/create` | `slashcommands-create` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/me` | `slashcommands-me` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/help` | `slashcommands-help` | `route_composer` | DDP `slashCommand` | `popup.rs` | done |
| `/shrug` `/tableflip` `/unflip` `/gimme` `/lennyface` | `slashcommand-asciiarts` | `route_composer` (`clientOnly` is false; the server rewrites and `sendMessage`s) | DDP `slashCommand` | `popup.rs` | done |
| `/slackbridge-import` | `rocketchat-slackbridge/client` | listed when `commands.list` returns it | DDP `slashCommand` | `popup.rs` | done |
| `+` Computer upload | `messageBoxActions.js` `file-upload` | `upload::pick` | REST `POST /api/v1/rooms.upload/:rid` | `upload.rs` | done |
| Multiple files | `messageBoxActions.js` `multiple` | `upload::pick` queues every file, last first | REST `rooms.upload` | `upload.rs` | done |
| Drop files on the room | `room.js` `dropped .dropzone-overlay` | `dropfile.rs` overlay, `upload::enqueue_paths` | REST `rooms.upload` | `dropzone.rs` | done |
| Paste image | `messageBox.js` clipboard files | `paste.rs` | REST `rooms.upload` | `paste.rs` | done |
| Audio message (mic) | `messageBox__audioMessage` | `record.rs` | REST `rooms.upload` | `audio.rs` | done |
| Video message | `messageBoxActions.js` `video-message`, `VRecDialog` | `vrec.rs` dialog above the message box. Record, then stop, writes `video/webm`. Ok opens the upload preview as `Video record.webm`. No camera leaves record disabled | REST `rooms.upload` | `video.rs` | done |
| Share location | `messageBoxActions.js` `share-location`, `mapview.js` | `location.rs` dialog. The menu needs MapView and a GeoClue fix | DDP `sendMessage` `location` | `location.rs` | done |
| WebDAV from the `+` menu | `rocketchat-webdav/client/startup/messageBoxActions.js` | `webdav.rs` `plus_entries`. Add Server opens the account form. Each account opens the file picker | DDP `addWebdavAccount`, `getWebdavFileList`, `getFileFromWebdav`, then `rooms.upload` | `webdav.rs` | done |

Typing `/` at the start of the composer opens the command popup (`messagePopupSlashCommand`: bold `/name`, the params hint, italic description on the right). Up and Down move, Tab or Enter or a click inserts `/name `, Escape closes. Keys are ignored during an IME preedit. A known command calls DDP `slashCommand` with `{ cmd, params, msg: { _id, rid, msg } }`. `Message_AllowUnrecognizedSlashCommand` defaults to false, so an unknown name (or a command the user may not run) is a local message from `InternalHubot_Username` (`rocket.cat`) using the `No_such_command` string. When that setting is true, the text is sent as a normal message. A lone `/` or `/ cmd` does not match the command pattern and is always sent as text. `/open` is the only `clientOnly` command in 0.74.3. `/me` and the ascii-art commands are server commands (`clientOnly` is false); the server callback rewrites the text and calls `sendMessage`.

The formatting toolbar follows `markdownButtons`. The default parser is `original` (`*bold*`, `_italic_`, `~strike~`, `` `code` ``, and a fence with a trailing space). `marked` uses `**bold**` and `~~strike~~`. `disabled` hides those buttons. A click wraps the selection, or the caret when nothing is selected, and a second click on the same markers removes them. `Message_ShowFormattingTips` off hides the row. The KaTeX item is the link `https://khan.github.io/KaTeX/function-support.html` when `Katex_Enabled` is on: `$$KaTeX$$` if dollar syntax is on, otherwise `\[KaTeX\]` if parenthesis syntax is on. macOS Ctrl or Command+B / I calls the same wrap. Keys during an IME preedit stay with the input method.

WebDAV is a `+` group when `Webdav_Integration_Enabled` is on (it defaults off). The title is the literal `WebDAV`. Add Server opens the account form (`name` optional, server URL, username, and password required). An empty required field keeps the form and shows `Field_required`. Confirm calls DDP `addWebdavAccount`. Each account is one row, labeled `name` or `username@server` with one leading `http://` or `https://` removed. A repeated label is omitted, matching `actions.add`. Choosing it opens the file picker at `/` (`getWebdavFileList`). A directory lists that folder. Back walks to the parent. A file calls `getFileFromWebdav` and opens the upload preview (name and description), then `rooms.upload`. A failed listing or download toasts the server message, or `Failed_to_get_webdav_file` for a missing file body, and closes the picker. Back leaves the picker open. Enter in the account form submits. Escape closes the form or the picker. An IME preedit keeps the key.

## Messages

| Feature | RC source | zocket | Call | Test | Status |
| --- | --- | --- | --- | --- | --- |
| History, older pages | `RoomHistoryManager.js` `loadHistory` | `load_older` | DDP `loadHistory` | `history.rs` | done |
| `loadNextMessages` | `RoomHistoryManager` `getMoreNext` | `load_next` when the list is scrolled to the bottom while `hasMoreNext` | DDP `loadNextMessages` | `history.rs` | done |
| `loadMissedMessages` | `RoomManager` after reconnect | `load_missed` for every room `RoomSlots` still has open | DDP `loadMissedMessages` | `history.rs` | done |
| Realtime for the open room | `RoomManager.js` `stream-room-messages` | `client.rs` subscribe | `stream-room-messages` | `ddp.rs` | done |
| Keep several rooms open (`rc-maxRoomsOpen`) | `RoomManager.js` | `RoomSlots` keeps the default 5 (`rc-maxRoomsOpen` in `servers.json`). A ready room reopens without `loadHistory` and restores scroll. Opening it closes the least recently seen past the cap. Each open room keeps `stream-room-messages`, `deleteMessage`, and `deleteMessageBulk`. Typing stays on the room on screen. `t: command` is not inserted. Logout closes the set. Reload still refetches the room on screen | `stream-room-messages` | `rooms_open.rs` | done |
| Unread divider | `.first-unread` | `view.rs` `first_unread` | subscription `ls` | no | done |
| Jump to recent / new messages | room scroll chrome | `on_jump_recent`. Scrolled up scrolls to the tail. `moreAfter` reloads `loadHistory(rid, null, 50, ls)` | — | `history.rs`, `scroll.rs` | done |
| Mark read on focus | `readMessages.js` | `readMessages` when the room is open | DDP `readMessages` | no | done |
| Unread and mention badges | `subscription.js` `unread`, `userMentions`, `groupMentions` | `view.rs` sidebar | `subscriptions-changed` | `notify.rs` | done |
| Hide unread on a room | `hideUnreadStatus` | `view.rs` | subscription field | `notify.rs` | done |
| Typing, incoming | `msgTyping.js` `onRoom` (drops `shownName`) | `main.rs` typing list, `view.rs` `typing` | `stream-notify-room` `typing` | `ddp.rs`, `typing.rs` `is_own_typing` | done |
| Typing, outgoing | `msgTyping.js` `start`/`stop`; `chatMessages.js` `keyup`, `send`, `update` | `typing.rs` `ComposerTyping`; `main.rs` composer, send, room switch | DDP `stream-notify-room` `[rid/typing, shownName, bool]` | `typing.rs` | done |
| Send | `chatMessages.send` DDP `sendMessage` | `send_message` | REST `chat.sendMessage` | no | done |
| Edit | `MessageAction.js` `edit-message` | `message_items`, `submit_edit` | DDP `updateMessage` | `editmsg.rs` | done |
| Delete | `delete-message` | `ask_delete` | DDP `deleteMessage` | `editmsg.rs` | done |
| Delete event and tombstone | `deleteMessage` stream, `t:rm` | `ddp.rs` handlers | `stream-notify-room` `deleteMessage` | `ddp.rs` | done |
| Reply | `MessageAction.js` `reply-message` | `begin_reply` shows the preview; send prepends the permalink | local, same string as `chatMessages.send` | `reply.rs` | done |
| Quote | `quote-message` | `begin_reply` with `mention` false | local, permalink without `@username` | `reply.rs` | done |
| Permalink | `permalink` `getPermaLink` | `permalink` | clipboard; `getSingleMessage` not used | no | done |
| Copy message text | `copy` | `message_menu` `"copy"` | clipboard | `copy.rs` | done |
| Star / unstar | `message-star/client/actionButton.js` | `message_call` | REST `chat.starMessage` / `chat.unStarMessage` | no | done |
| Pin / unpin | `message-pin/client/actionButton.js` | `message_call` | REST `chat.pinMessage` / `chat.unPinMessage` | no | done |
| Ignore | `MessageAction.js` `ignore-user` | `message_items` `ignore_menu_id` | DDP `ignoreUser` | `ddp.rs`, `view.rs` | done |
| Unignore on the message menu | `unignore-user` | `message_items` when `subscription.ignored` contains the author | DDP `ignoreUser` `ignore: false` | `ddp.rs`, `view.rs` | done |
| Mark unread | `message-mark-as-unread` `unreadMessages` | `message_call` `"unread"`, then home | DDP `unreadMessages` | `ddp.rs`, `view.rs` | done |
| Add reaction | `reactions/client/init.js` group `message` | hover button, emoji picker | REST `chat.react` | no | done |
| Toggle an existing reaction | `init.js` click `li` | `room.slint` reaction click | REST `chat.react` | no | done |
| Who reacted (tooltip) | `init.js` `.people` | hover waits 300ms, then the names and `Reacted with :emoji:` | — | `reaction.rs` | done |
| Message info / read receipts | `imports/message-read-receipt/client/room.js` | `message_items` `msg:info`, `ReceiptDialog` | DDP `getReadReceipts` | `receipt.rs`, `view.rs` | done |
| Read receipt check | `message.html` `.read-receipt` | `room.slint` check, `receipt_mark` | message `unread` | `receipt.rs` | done |
| Snippet | `message-snippet/client/actionButton.js` | menu, name dialog, snippet flex tab, `/snippet/:id/:name` page | DDP `snippetMessage`, publication `snippetedMessages` / `snippetedMessage`, `GET /snippet/download` | `snippet.rs`, `view.rs` | done |
| Toggle translation | `autotranslate/client/lib/actionButton.js` | menu row and the language icon; the flex tab saves the room switch and language | DDP `autoTranslate.translateMessage`, `autoTranslate.saveSettings`, `autoTranslate.getSupportedLanguages` | `translate.rs`, `view.rs` | done |
| Save file to WebDAV | `rocketchat-webdav/client/actionButton.js` | menu row when the setting is on, the room is subscribed, an account exists, and the message has `file`. A click lists accounts and uploads `attachment.title` | DDP `uploadFileToWebdav` | `webdav.rs`, `view.rs` | done |
| Action links under a message | `message.html` `.actionLinks` | centered buttons under the body; a click calls the handler. `joinJitsiCall` after `jitsiTimeout` shows `Call Already Ended`. While the timeout is open, the click opens the Jitsi tab | DDP `actionLinkHandler` | `action_link.rs` | done |
| Broadcast reply button | `message.html` `js-reply-broadcast` | Reply on another person's message opens their DM and quotes without `@` | DDP `createDirectMessage` when the DM is new | `reply.rs` | done |
| Threads | not in 0.74.3 | — | — | no | n/a |
| Discussions | not in 0.74.3 | — | — | no | n/a |

`report-abuse` is a click handler in `packages/rocketchat-ui-utils/client/lib/popover.js` and is not registered with `MessageAction.addButton` in this tag, so it is not a visible menu row.

Action links are the `actionLinks` map or array on the message (`message.js` `_.map`, so an array is keyed `"0"`, `"1"`, …). The label is `i18nLabel` when set, otherwise `label`. A click always calls DDP `actionLinkHandler(name, messageId)`. `joinJitsiCall` shows `Call Already Ended` when `room.jitsiTimeout` is missing or not in the future. While it is still open, the click opens the Jitsi tab.

Snippet is the message menu row when `Message_AllowSnippeting` is on (it defaults off), the user has `snippet-message`, and the message is not already snippeted. The dialog title and prompt are the hardcoded English strings. An empty name keeps the dialog and shows `You need to write something!`. Confirm calls DDP `snippetMessage`. The flex tab `snippeted-messages` subscribes to `snippetedMessages`. The system line `message_snippeted` links to the snippet page, which subscribes to `snippetedMessage` and downloads `GET /snippet/download/:id/:name`.

Auto-translate is the menu row and the flex tab when `AutoTranslate_Enabled` is on (it defaults off) and the user has `auto-translate`. The row is hidden on the viewer's own messages. A click calls `autoTranslate.translateMessage` until `translations[language]` exists, then flips the local `autoTranslateShowInverse` flag. The room switch and language call `autoTranslate.saveSettings`. The language list is `autoTranslate.getSupportedLanguages`. A regional tag missing from that list is cut to two letters (`en-US` → `en`). The language icon is `showTranslated`.

Save to WebDAV is the last message-menu row when the setting is on, the room is subscribed, at least one account is published, and `message.file` is set. The click lists every account. Choosing one downloads `attachment.title_link` (session auth on this server only) and calls DDP `uploadFileToWebdav` with the file bytes as EJSON `$binary` and `attachment.title` as the name. Success toasts `File_uploaded`. A failure toasts the server message. My Account shows Integrations, with icon `code`, only while the setting is on. That page lists the accounts. Remove calls `removeWebdavAccount` for the selected id and toasts `webdav-account-removed`. The publication is `webdavAccounts`.

## Account preferences

The form order matches `packages/rocketchat-ui-account/client/accountPreferences.html`. Save is `main.rs` `save_preferences`, REST `POST /api/v1/users.setPreferences` (the web client calls DDP `saveUserPreferences`). `prefs.rs` `FORM`.

| Preference | Applied in the client? | Test | Status |
| --- | --- | --- | --- |
| Language | yes. Every `packages/rocketchat-i18n` file from 0.74.3. Save applies that catalog; a missing string falls back to English. Message clocks and the shell menu stay on the English formatter except Japanese | `prefs.rs`, `i18n.rs` | done |
| Don't ask again list, Remove | the box lists `{action, label}`; a click selects one; Remove drops it; Save calls DDP `saveUserPreferences`. Hide room shows Don't ask me again and skips when `hideRoom` is listed | `prefs.rs` | done |
| Enable auto away | `away.rs` runs the 2.3.0 idle timer when the preference is on (default on) | `away.rs` | done |
| Idle time limit | seconds until `UserPresence:away`; missing or `0` uses 300 | `prefs.rs` `auto_away_ms` | done |
| Test desktop notifications | `present.rs` `show_test` | no | done |
| Enable desktop notifications (permission button) | `default` shows Enable and `getDesktopPermission`. Allow stores `granted` and shows Test. Block stores `denied` and hides the button. Toasts wait for `granted` | `audio_assets.rs` | done |
| Notification duration | `present.rs` `effective_duration` | `notify.rs` | done |
| Desktop default (all / mentions / nothing) | saved; the server decides the `notification` event | `notify.rs` | done |
| Mobile default | saved | `notify.rs` | done |
| Email mode | saved | no | done |
| Unread tray icon alert | `present.rs` `tray_summary` | `notify.rs` | done |
| Message time format | `i18n.rs` `message_time`: `0` is localized `LT`, `1` is `h:mm A`, `2` is `H:mm` | `i18n.rs` | done |
| Use emojis | off leaves `:shortcode:` and unicode as text (`emojiParser`) and dims the composer icon (`messageBox.js` `isEmojiEnable`). The ASCII row hides. The `:` popup stays closed | `prefs.rs`, `markdown.rs` | done |
| Convert ASCII emoji | `emoji.rs` `convert_ascii` before layout; default on | `emoji.rs` | done |
| Auto-load images | off shows `click to load` (`gallery.rs` `image_paint`); a click sets `forced_images` and fetches | `gallery.rs` | done |
| Save mobile bandwidth | `oembedImageWidget.js` hides the image only when `Meteor.Device.isPhone()` and the preference are on, until `downloadImages` is set. This desktop client is not a phone, so images stay | `oembed.rs` | done |
| Collapse embedded media | images and audio start collapsed (`gallery.rs` `image_paint`). The per-message chevron is the attachment collapse row | `gallery.rs` | done |
| Hide usernames | `room.slint` hides the name and `@username`; the time stays | `prefs.rs` | done |
| Hide roles | `view.rs` hides badges | `view.rs` | done |
| Hide flex tab | a click in the message column below the header closes the open flex tab (`dropzone.rs` `hides_flex_on_click`). Default off | `dropzone.rs` | done |
| Hide avatars (messages) | `room.slint` `hide-avatars` hides the picture; the 36px slot stays | `prefs.rs` | done |
| Message view mode | `0` normal, `1` cozy, `2` compact (`room.slint` `view-mode`) | `prefs.rs` | done |
| Enter behavior | `compose.rs` `enter_action` reads `sendOnEnter` | `compose.rs` | done |
| Room counter on the sidebar | section badge when `roomCounterSidebar` is on (`group.rs` `count`) | `group.rs` | done |
| Highlights | `highlight-words` wraps the word; a hit inside an http(s) URL is left plain (`flow.rs` `layout_with`) | `highlight.rs` | done |
| New room sound | None, `Door (Default)`, then `CustomSounds.getList`. A change plays that file | `audio_assets.rs` | done |
| New message sound | None, `Chime (Default)`, then the same list. Playback uses the saved id | `audio_assets.rs` | done |
| Mute focused conversations | `present.rs` `mute_focused` | `notify.rs` | done |
| Sound volume | `sound::play` | no | done |
| Download my data | `requestDataDownload` `{ fullExport: false }`, then the success modal | `prefs.rs` `download_dialog` | done |
| Export my data | same method with `fullExport: true` | `prefs.rs` `download_dialog` | done |

| Feature | RC source | zocket | Call | Test | Status |
| --- | --- | --- | --- | --- | --- |
| Profile: name, username, email, password | `accountProfile.js` `saveUserProfile` | `save_profile` | REST `users.updateOwnBasicInfo` | no | done |
| Avatar URL, upload, reset | `accountProfile.js` | `profile_action` | REST `users.setAvatar` / `users.resetAvatar`, DDP `setAvatarFromService` | no | done |
| Security: enable, QR, verify, codes, disable, regenerate | `accountSecurity.js` | `on_security_action` | DDP `2fa:enable`, `2fa:validateTempToken`, `2fa:disable`, `2fa:regenerateCodes` | `totp.rs` parse | done |
| Personal access tokens | `imports/personal-access-tokens/client` | `token_action` | REST `users.getPersonalAccessTokens` and the generate / regenerate / remove routes | no | done |
| WebDAV accounts | `accountIntegrations.html` | Integrations in My Account when `Webdav_Integration_Enabled` is on. The list is `webdavAccounts`. Remove calls `removeWebdavAccount` for the selected id | DDP `removeWebdavAccount`, publication `webdavAccounts` | `webdav.rs` | done |

## Room notification options

`pushNotificationsFlexTab`, saved by `save_alerts`.

| Option | Call | Test | Status |
| --- | --- | --- | --- |
| Receive alerts / mute all | DDP `saveNotificationSettings` `disableNotifications` | `notify.rs` | done |
| Mute group mentions | `muteGroupMentions` | `notify.rs` | done |
| Show unread counter | `hideUnreadStatus` | `notify.rs` | done |
| Desktop alerts | `desktopNotifications` | `notify.rs` | done |
| Audio alerts | `audioNotifications` | `notify.rs` | done |
| Sound | None, Default (`0`), then audio assets. Save is `saveAudioNotificationValue`. `0` plays `newMessageNotification` | `audio_assets.rs`, `notify.rs` | done |
| Desktop duration | `saveDesktopNotificationDuration` | `notify.rs` | done |
| Mobile push | `mobilePushNotifications` | `notify.rs` | done |
| Email | `emailNotifications` | `notify.rs` | done |
| Desktop toast and sound | `stream-notify-user` `notification` and `audioNotification` (`present.rs` `on_desktop`) | `notify.rs` | done |

## Members, user card, presence

`userActions.js` actions that `view.rs` `user_actions` builds, dispatched by `dispatch_user_action`.

| Action | Call | Test | Status |
| --- | --- | --- | --- |
| Direct message | DDP `createDirectMessage` | `view.rs` | done |
| Block / unblock | DDP `blockUser` / `unblockUser` | `view.rs` | done |
| Set / remove owner | DDP `addRoomOwner` / `removeRoomOwner` | `view.rs` | done |
| Set / remove leader | DDP `addRoomLeader` / `removeRoomLeader` | `view.rs` | done |
| Set / remove moderator | DDP `addRoomModerator` / `removeRoomModerator` | `view.rs` | done |
| Ignore / unignore | DDP `ignoreUser` | `view.rs` | done |
| Mute / unmute | DDP `muteUserInRoom` / `unmuteUserInRoom` | `view.rs` | done |
| Remove from room | DDP `removeUserFromRoom` | `view.rs` | done |
| Video call buttons | WebRTC | — | missing |
| Set admin, activate, delete user, reset E2E key | not on this card. `userDetailShowAdmin()` returns true on `RoomTypeConfig`, and `c`, `p`, `d`, and `l` do not override it, so the flex tab always passes `hideAdminControls`. Edit, delete, make or remove admin, and activate are the admin user screen | `view.rs` | n/a |
| Set own status | DDP `UserPresence:setDefaultStatus` | no | done |
| See others online / away / busy / offline | publication `activeUsers` | `presence.rs` | done |
| Auto-away while idle | `away.rs` calls `UserPresence:away` / `UserPresence:online` after the idle limit when `statusDefault` is online | `away.rs` | done |
| User card fields | `fullUserData` in `paint_user` | `presence.rs` | done |

## Files, markdown, emoji, previews

| Feature | RC source | zocket | Call | Test | Status |
| --- | --- | --- | --- | --- | --- |
| Inline image | `messageAttachment` | `gallery.rs` | `GET /file-upload/:id/:name` | `gallery.rs` | done |
| File row and download | same | download control | same, with auth cookies | `upload.rs` | done |
| Audio play | attachment `audio_url` | `room.slint` play | same | `audio.rs` | done |
| Inline video | attachment `video_url`, `<video controls class="inline-video">` | the `.inline-video` box under the title when `mediaCollapsed` is false (max 480×270, 150px in compact). Play, the track, and the first frame. The soundtrack plays. Title and download stay | `GET` `video_url` | `upload.rs` `attachment_video_url`, `oembed.rs` `video_box` | done |
| PDF canvas | `message.js` `renderPdfToCanvas`, `isPDF` | page 1 at scale 0.5 (`pdftoppm -r 36`) while the attachment is not collapsed. The loading icon shows until the page is ready. A file that will not render stays the title and download | `GET /file-upload` | `upload.rs` | done |
| Collapse attachment | `messageAttachment` collapse, `room.js` `click .collapse-switch` | chevron on a titled top-level attachment. Writes `attachments.<index>.collapsed` locally, and `urls.<index>.collapsed` when `urls` is set. `icon-right-dir` when collapsed | local minimongo `$set`, not a DDP method | `upload.rs` | done |
| Lightbox | `photoswipe.js` | `open_lightbox` | `GET /file-upload` | `gallery.rs` | done |
| Upload progress and cancel | `fileUpload.js` | `upload.rs` | REST `rooms.upload` | `upload.rs` | done |
| Bold, italic, strike, code, links | `rocketchat-markdown` original | `markdown.rs` `to_styled` | — | `markdown.rs` | done |
| Mentions `@user` `@all` `@here` | `rocketchat-mentions` | `markdown.rs`, chips in `room.slint` | — | `markdown.rs` | done |
| `#channel` chips | mentions package | `Mentions.channels` | — | `markdown.rs` | done |
| Unicode and `:shortcode:` emoji | `rocketchat-emoji-emojione` | `emoji.rs` atlas | — | `emoji.rs` | done |
| Jumbo emoji | message CSS | `flow.rs` big flag | — | no | done |
| Custom emoji | `listEmojiCustom`, `/emoji-custom/` | `emoji.rs` | DDP `listEmojiCustom` | `emoji.rs` | done |
| Custom emoji live add/remove | `updateEmojiCustom` / `deleteEmojiCustom` | `stream-notify-logged`, then the list and image cache | same events | `emoji.rs` | done |
| ASCII emoji conversion | `emojiParser` + emojione `ascii` | `emoji.rs` `convert_ascii` | — | `emoji.rs` | done |
| oEmbed / link preview | `packages/rocketchat-oembed/client` `oembedUrlWidget`, `oembedFrameWidget`, `oembedVideoWidget`, `oembedSandstormGrain`, `message.js` `hasOembed`, `room.js` `click .collapse-switch` | `oembed.rs` `message_previews`, `room.slint` `LinkPreviewView`. The X writes `urls.N.collapsed` locally (`collapse_update`); `API_Embed` and `collapseMediaByDefault` are honored. A direct image opens PhotoSwipe. Audio is the player. The frame is the iframe `src` at the tag size (a click opens it; the HTML is not painted). The video is `.inline-video` (play, track, first frame, soundtrack). The grain button calls `sandstormOffer` | local minimongo `$set`; DDP `sandstormOffer` for a grain | `oembed.rs`, `gallery.rs` | done |
| KaTeX | `rocketchat-katex` `Katex.find_latex` | delimiters match (`Katex_Parenthesis_Syntax` default on, `Katex_Dollar_Syntax` default off). A feasible expression is Unicode the UI font draws: Greek, a fixed operator set, linear `(a)/(b)`, `√`, and superscripts ¹²³⁴. Other scripts are `^( )` and `_( )`. Environments, matrices, accents, and unknown commands stay the TeX source, with markdown characters fullwidth. No KaTeX HTML, math italic, or `katex-error` string. Variant Greek the font lacks uses the primary letter | — | `katex.rs` | partial |
| Highlight words | `rocketchat-highlight-words` `highlightWords` | `highlight.rs` `highlight_html`, drawn in `room.slint` | — | `highlight.rs` | done |
| Quote attachment block | `message-attachments` | author, attachment time, markdown text, nested attachments. The time follows `message_link` | `loadSurroundingMessages` when the id is not loaded | `quote.rs` | done |
| Avatars | `server/startup/avatar.js` `GET /avatar/:username` | `avatar.rs`, `fetch_avatars` | `GET /avatar/:name` | `avatar.rs` color | done |
| Avatar changed by someone else | `client/notifications/updateAvatar.js` | `stream-notify-logged` `updateAvatar` drops the cached picture and downloads it again | same event | `ddp.rs` | done |

Custom emoji renders after `listEmojiCustom`. An admin add, edit, or delete in this client reloads that list after the method returns. Another client's `updateEmojiCustom` / `deleteEmojiCustom` arrives on `stream-notify-logged` and updates the same list. Avatars download real images and paint the generated initial when the server would. `updateAvatar` drops that username's picture and downloads it again.

## Admin (what a permitted user sees)

`packages/rocketchat-ui-admin/client/adminFlex.html` and `AdminBox.addOption` sites.

| Screen | RC source | zocket | Call | Test | Status |
| --- | --- | --- | --- | --- | --- |
| Info | `adminInfo.js` | admin info page | DDP `getStatistics`, `instances/get`, `getServerInfo` | `admin.rs` | done |
| Users list, search, 50-row window | `adminUsers.js` | admin users. A row opens user info | publication `fullUserData` | `admin.rs` | done |
| Invite user | `adminUsers.js` `invite-user` | admin invite panel | DDP `sendInvitationEmail` | `admin.rs` | done |
| Add / edit user | `adminUserEdit` `userEdit` | admin add and edit. Password and Random are the 0.74.3 reset | DDP `insertOrUpdateUser` | `admin.rs` | done |
| Admin user info | `adminUserInfo` `userInfo` `userActions.js` | admin user info. Edit, delete, make or remove admin, activate or deactivate | publication `fullUserData`; DDP `deleteUser`, `setUserActiveStatus`, `setAdminStatus` | `admin.rs` | done |
| Rooms list, type filter | `adminRooms.js` | admin rooms. A row opens room info | publication `adminRooms` | `admin.rs` | done |
| Admin room info and edit | `adminRoomInfo` | admin room info. Name, topic, type, archive, and read-only. A default channel confirms before the type changes. Delete confirms | DDP `saveRoomSettings`, `archiveRoom`, `unarchiveRoom`, `eraseRoom`, `getRoomRoles` | `admin.rs` | done |
| Make room default | `channelSettingsDefault` | Default row on room info, channels only | DDP `saveRoomSettings` `default` | `admin.rs` | done |
| Settings group list | `adminFlex.js` | groups filtered on the translated label. A group opens its editor | `private-settings/get` | `admin.rs` | done |
| Edit a setting | `admin.js` `saveSettings` | string, password, int, boolean, select, language, color, and code edit in place. Save sends changed rows. Cancel restores. Reset uses `packageValue`. Action buttons call the setting's method. Asset and room pick stay read-only | DDP `saveSettings` | `admin_pages.rs` | done |
| Import | `adminFlex.html` `run-import` | — | — | no | missing |
| Permissions | `rocketchat-authorization/client/startup.js` | role columns and permission rows. A checkbox calls add or remove. New and edit save the role, and the user list adds and removes | DDP `permissions/get`, `authorization:addPermissionToRole`, `authorization:removeRoleFromPermission`, `authorization:saveRole`, `authorization:addUserToRole`, `authorization:removeUserFromRole`, `authorization:deleteRole` | `admin_pages.rs` | done |
| Custom emoji admin | `rocketchat-emoji-custom/client/admin` | admin emoji page. Search filters the loaded window. Add, edit, and delete | DDP `fullEmojiData`, `insertOrUpdateEmoji`, `uploadEmojiCustom`, `deleteEmojiCustom` | `emoji.rs` | done |
| Custom sounds admin | `rocketchat-custom-sounds/client/admin` | admin sounds page. Search filters the loaded window. Play loads the file. Add, edit, and delete | DDP `customSounds`, `insertOrUpdateSound`, `uploadCustomSound`, `deleteCustomSound` | `custom_sound.rs` | done |
| Integrations | `rocketchat-integrations/client/startup.js` | list, new incoming or outgoing, edit, and delete. Outgoing History subscribes to `integrationHistory` at 25 and adds 25 at the bottom. Replay and Clear History call the 0.74.3 methods. The Zapier page is an external script with no web view | DDP `integrations`, `integrationHistory`, `replayOutgoingIntegration`, `clearIntegrationHistory`, `addIncomingIntegration`, `updateIncomingIntegration`, `deleteIncomingIntegration`, `addOutgoingIntegration`, `updateOutgoingIntegration`, `deleteOutgoingIntegration` | `admin_pages.rs` | partial |
| OAuth apps | `rocketchat-oauth2-server-config/client/admin` | — | — | no | missing |
| Mailer | `rocketchat-mail-messages/client/startup.js` | from, dry run, query, subject, and body. Send requires `[unsubscribe]` | DDP `Mailer.sendMail` | `admin_pages.rs` | done |
| View logs | `rocketchat-logger/client/viewLogs.js` | stdout lines, oldest first, ANSI stripped. Refresh subscribes again | DDP `stdout` | `admin_pages.rs` | done |
| Apps | `rocketchat-apps/client/orchestrator.js` | — | — | no | missing |
| Cloud | `rocketchat-cloud/client/index.js` | — | — | no | missing |

## Livechat agent console

The agent sidebar is `packages/rocketchat-livechat/client/views/sideNav/livechat.html`. Current chats, the queue, the visitor-info tab, and past chats are in. The other manager screens under `client/views/app` are still missing.

| Feature | RC source | zocket | Call | Test | Status |
| --- | --- | --- | --- | --- | --- |
| Agent status toggle | `sideNav/livechat.js` `.livechat-status` | Livechat section header. Available is `icon-toggle-on` in green; anything else is `icon-toggle-off` | DDP `livechat:changeLivechatStatus` | `livechat.rs` | done |
| Open livechat rooms | `sideNav/livechat.html` `rooms` | Livechat section first (room-type order 5). Open `t: l` subscriptions, sorted by `fname`. Unread lifts them out when that section is on. Favorites stay in both lists. Hidden when `Livechat_enabled` is off or `view-l-room` is missing | `subscriptions.get` `t: l` | `livechat.rs` | done |
| Livechat room header | `header.js` `channelIcon` `l`, `LivechatRoomType.roomName` | livechat icon, room document `name` then `fname` then `label`, topic. The bar leads with Visitor info, then files, starred, and notifications (`TabBar` order, size 4). Past chats is the kebab item `visitor-history` (order 11). Knowledge base is not on the bar yet. A room with `open` not `true` is read-only (`canSendMessage`) | — | `livechat.rs` | done |
| Current chats | `livechatCurrentChats` | Manager sidebar, Current chats. Name, agent, status, and moment `L` dates filter `livechat:rooms` at 20. Load more adds 20. A row opens the room. The trash icon confirms, then calls `livechat:removeRoom`, only when the room is closed and `remove-closed-livechat-rooms` is granted. A date that is not moment `L` is left out of the query | DDP `livechat:rooms`, `livechat:agents`, `livechat:removeRoom` | `livechat.rs` | done |
| Queue | `livechatQueue` | Sidebar row `Queue` when `Livechat_Routing_Method` is `Least_Amount` and the user is a `livechat-manager`, or available while `Livechat_show_queue_list_link` is on. The page lists enabled departments by name. Each table is agents sorted by count, order, then username. Show offline starts unchecked and lists every queue user; otherwise a user needs a `users` row whose status is not offline and an `agentUsers` row with `statusLivechat` `available`. No permission shows `You_are_not_authorized_to_view_this_page` | DDP `livechat:queue`, `livechat:agents`, `livechat:departments` | `livechat.rs` | done |
| Dashboard | `livechatDashboard` | — | — | no | missing |
| Departments and department form | `livechatDepartments`, `livechatDepartmentForm` | — | — | no | missing |
| Custom fields and custom field form | `livechatCustomFields`, `livechatCustomFieldForm` | — | — | no | missing |
| Triggers, conditions, actions | `livechatTriggers`, `triggers/` | — | — | no | missing |
| Appearance | `livechatAppearance` | — | — | no | missing |
| Installation | `livechatInstallation` | — | — | no | missing |
| Integrations, webhook, Facebook | `livechatIntegrations`, `integrations/` | — | — | no | missing |
| Users (agents) | `livechatUsers` | — | — | no | missing |
| Office hours | `livechatOfficeHours` | — | — | no | missing |
| Analytics, date range, real-time monitor | `analytics/` | — | — | no | missing |
| Visitor info, edit, close, forward, navigation | `tabbar/visitorInfo`, `visitorEdit`, `visitorForward`, `visitorNavigation` | Header button `visitor-info`. The card shows name, status (only with `userAgent`), emails, phones, login times, IP, OS, browser, Facebook, SMS, topic, and tags. Edit saves `livechat:saveInfo`. Close asks for a comment, then `livechat:closeRoom`. Forward offers an available agent or an enabled department, then `livechat:transfer`. Return (Guest Pool) calls `livechat:returnAsInquiry`. Custom fields hide `visibility: hidden`. Navigation history is `livechat:visitorPageVisited`, newest first | DDP `livechat:visitorInfo`, `livechat:getCustomFields`, `livechat:visitorPageVisited`, `livechat:saveInfo`, `livechat:closeRoom`, `livechat:transfer`, `livechat:returnAsInquiry`, `livechat:agents`, `livechat:departments` | `livechat.rs` | done |
| Past chats | `tabbar/visitorHistory` | Kebab item on a livechat room. The list subscribes to `livechat:visitorHistory` for the open room and shows other rooms of `v._id`, newest `ts` first. The title is moment `L LTS`, plus ` - label` when the room has one. A row opens that room | DDP `livechat:visitorHistory` | `livechat.rs` | done |
| Not subscribed / external search | `livechatNotSubscribed`, `externalSearch` | — | — | no | missing |

## How to read this against the matrix

`docs/parity-matrix.md` is the gate table. Where it still said `todo` for status, avatars, preferences, user info, typing, favorites, or mark-read, this audit is the correction. A row there stays `partial` when any child row here is partial or missing.
