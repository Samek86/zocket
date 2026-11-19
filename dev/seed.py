#!/usr/bin/env python3
"""Seed a local Rocket.Chat 0.74.3 dev server with throwaway rooms and messages.

Uses only the Python standard library. Credentials default to the values in
dev/docker-compose.yml. Override with ZOCKET_BASE_URL, ZOCKET_ADMIN_USER,
and ZOCKET_ADMIN_PASS.
"""

from __future__ import annotations

import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

BASE = os.environ.get("ZOCKET_BASE_URL", "http://127.0.0.1:3000").rstrip("/")
ADMIN_USER = os.environ.get("ZOCKET_ADMIN_USER", "admin")
ADMIN_PASS = os.environ.get("ZOCKET_ADMIN_PASS", "adminadmin")

TEST_USER = {
    "name": "Test User",
    "email": "tester@localhost",
    "password": "testertester",
    "username": "tester",
    "joinDefaultChannels": True,
    "verified": True,
}


class ApiError(RuntimeError):
    def __init__(self, method: str, path: str, status: int, body: str):
        super().__init__(f"{method} {path} -> {status}: {body[:500]}")
        self.status = status
        self.body = body


def request(method: str, path: str, payload=None, auth=None, retries: int = 8):
    data = None if payload is None else json.dumps(payload).encode()
    headers = {"Content-Type": "application/json"}
    if auth:
        headers["X-Auth-Token"] = auth["authToken"]
        headers["X-User-Id"] = auth["userId"]
    last_error = None
    for attempt in range(retries):
        req = urllib.request.Request(BASE + path, data=data, headers=headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=30) as resp:
                raw = resp.read().decode()
                return json.loads(raw) if raw else {}
        except urllib.error.HTTPError as exc:
            body = exc.read().decode(errors="replace")
            last_error = ApiError(method, path, exc.code, body)
            # "already exists" is success for an idempotent seed.
            if exc.code in {400, 401} and any(
                token in body
                for token in (
                    "already in use",
                    "already exists",
                    "error-field-unavailable",
                    "room-name-already-exists",
                    "error-duplicate-channel-name",
                    "is the same as what it would be changed to",
                    "error-room-archived",
                    "error-archived-duplicate-name",
                    "error-user-already-in-room",
                )
            ):
                return {"success": False, "already": True, "error": body}
            if exc.code == 429 or exc.code >= 500:
                time.sleep(1 + attempt)
                continue
            raise last_error from exc
        except urllib.error.URLError as exc:
            last_error = exc
            time.sleep(1 + attempt)
    raise RuntimeError(f"{method} {path} failed after retries: {last_error}")


def login() -> dict:
    body = request(
        "POST",
        "/api/v1/login",
        {"username": ADMIN_USER, "password": ADMIN_PASS},
        retries=30,
    )
    data = body.get("data") or {}
    if body.get("status") != "success" or "authToken" not in data:
        raise RuntimeError(f"login failed: {json.dumps(body)[:500]}")
    return {"authToken": data["authToken"], "userId": data["userId"], "me": data.get("me")}


def history_has(auth, kind: str, text: str, **params) -> bool:
    query = {**params, "count": 100}
    qs = urllib.parse.urlencode(query)
    body = request("GET", f"/api/v1/{kind}.history?{qs}", auth=auth)
    return any(msg.get("msg") == text for msg in body.get("messages") or [])


def main() -> int:
    print(f"base {BASE}")
    auth = login()
    print(f"logged in as {ADMIN_USER} userId={auth['userId']}")

    created = request("POST", "/api/v1/users.create", TEST_USER, auth)
    if created.get("already"):
        print(f"user {TEST_USER['username']} already exists")
    else:
        user = created.get("user") or {}
        print(f"created user {user.get('username')} id={user.get('_id')}")

    request("POST", "/api/v1/channels.join", {"roomId": "GENERAL"}, auth)
    print("joined #general")

    rooms = {}
    for name in ("zocket", "design"):
        result = request("POST", "/api/v1/channels.create", {"name": name}, auth)
        if result.get("already"):
            info = request("GET", f"/api/v1/channels.info?roomName={name}", auth=auth)
            channel = info.get("channel") or {}
            print(f"channel #{name} already exists id={channel.get('_id')}")
        else:
            channel = result.get("channel") or {}
            print(f"created channel #{name} id={channel.get('_id')}")
        rooms[name] = channel

    group = request("POST", "/api/v1/groups.create", {"name": "leadership"}, auth)
    if group.get("already"):
        info = request("GET", "/api/v1/groups.info?roomName=leadership", auth=auth)
        group_room = info.get("group") or {}
        print(f"private group leadership already exists id={group_room.get('_id')}")
    else:
        group_room = group.get("group") or {}
        print(f"created private group leadership id={group_room.get('_id')}")

    tester = request("GET", "/api/v1/users.info?username=tester", auth=auth).get("user") or {}
    if group_room.get("_id") and tester.get("_id"):
        try:
            request(
                "POST",
                "/api/v1/groups.invite",
                {"roomId": group_room["_id"], "userId": tester["_id"]},
                auth,
            )
            print("invited tester to leadership")
        except ApiError as exc:
            if "already" in exc.body or "error-user-already-in-room" in exc.body:
                print("tester already in leadership")
            else:
                raise

    dm = request("POST", "/api/v1/im.create", {"username": "tester"}, auth)
    dm_room = dm.get("room") or {}
    print(f"dm admin <-> tester id={dm_room.get('_id')}")

    messages = [
        ("channels", {"roomName": "general"}, "#general", "Hello from the zocket dev seed."),
        ("channels", {"roomName": "zocket"}, "#zocket", "Channel for the native client."),
        ("channels", {"roomName": "zocket"}, "#zocket", "Second message, so history has something to scroll."),
        ("channels", {"roomName": "design"}, "#design", "Design notes live here."),
        ("groups", {"roomName": "leadership"}, "leadership", "Private group message."),
        ("im", {"roomId": dm_room.get("_id")}, dm_room.get("_id"), "Direct message from admin to tester."),
    ]
    for kind, query, channel, text in messages:
        if not channel:
            continue
        if history_has(auth, kind, text, **query):
            print(f"already posted in {channel}: {text}")
            continue
        posted = request(
            "POST",
            "/api/v1/chat.postMessage",
            {"channel": channel, "text": text},
            auth,
        )
        msg = posted.get("message") or {}
        print(f"posted {msg.get('_id')} in {channel}: {text}")

    office(auth)
    print("seed done")
    return 0


# Fictional people for screenshots. Not real names from any company.
PEOPLE = [
    ("yamada", "山田 太郎", "yamada@localhost"),
    ("sato", "佐藤 花子", "sato@localhost"),
    ("suzuki", "鈴木 一郎", "suzuki@localhost"),
    ("tanaka", "田中 美咲", "tanaka@localhost"),
    ("takahashi", "高橋 健", "takahashi@localhost"),
]
PEOPLE_PASS = "zocketdev"

# Mirrors the owner's server where it differs from the 0.74.3 defaults:
# real names in the UI, Japanese room names, OTR on (already the default).
SETTINGS = {
    "UI_Use_Real_Name": True,
    "UTF8_Names_Validation": "[0-9a-zA-Z-_.\u3040-\u30ff\u3400-\u9fff\uff00-\uffef]+",
    "OTR_Enable": True,
    "Language": "ja",
}

# The owner's sidebar shows the unread group and avatars in the list.
ADMIN_PREFERENCES = {
    "language": "ja",
    "sidebarShowUnread": True,
    "sidebarShowFavorites": True,
    "sidebarGroupByType": True,
    "sidebarViewMode": "condensed",
    "sidebarHideAvatar": False,
}


def login_as(username: str, password: str) -> dict:
    body = request("POST", "/api/v1/login", {"username": username, "password": password})
    data = body.get("data") or {}
    return {"authToken": data["authToken"], "userId": data["userId"]}


def post_once(auth, kind: str, room_id: str, text: str, **extra) -> dict | None:
    if history_has(auth, kind, text, roomId=room_id):
        return None
    message = {"rid": room_id, "msg": text, **extra}
    return (request("POST", "/api/v1/chat.sendMessage", {"message": message}, auth).get("message")) or None


def ensure_room(auth, kind: str, name: str, members: list[str], **extra) -> dict:
    api = "channels" if kind == "c" else "groups"
    key = "channel" if kind == "c" else "group"
    result = request("POST", f"/api/v1/{api}.create", {"name": name, "members": members, **extra}, auth)
    if result.get("already") and "archived" in result.get("error", ""):
        print(f"{key} {name} already exists (archived)")
        return {"_id": None}
    if result.get("already"):
        info = request("GET", f"/api/v1/{api}.info?roomName={urllib.parse.quote(name)}", auth=auth)
        room = info.get(key) or {}
        print(f"{key} {name} already exists id={room.get('_id')}")
        return room
    room = result.get(key) or {}
    print(f"created {key} {name} id={room.get('_id')}")
    return room


def upload_once(auth, kind: str, room_id: str, filename: str, payload: bytes, mime: str, msg: str) -> None:
    files = request("GET", f"/api/v1/{ 'channels' if kind == 'c' else 'groups' }.files?roomId={room_id}", auth=auth)
    if any(f.get("name") == filename for f in files.get("files") or []):
        return
    boundary = "zocketseedboundary"
    body = (
        f"--{boundary}\r\nContent-Disposition: form-data; name=\"msg\"\r\n\r\n{msg}\r\n"
        f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n"
        f"Content-Type: {mime}\r\n\r\n"
    ).encode() + payload + f"\r\n--{boundary}--\r\n".encode()
    req = urllib.request.Request(
        BASE + f"/api/v1/rooms.upload/{room_id}",
        data=body,
        method="POST",
        headers={
            "Content-Type": f"multipart/form-data; boundary={boundary}",
            "X-Auth-Token": auth["authToken"],
            "X-User-Id": auth["userId"],
        },
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        resp.read()
    print(f"uploaded {filename}")


def sample_png(width: int = 320, height: int = 200) -> bytes:
    import struct
    import zlib

    rows = []
    for y in range(height):
        row = bytearray([0])
        for x in range(width):
            row += bytes((29 + x * 120 // width, 116 + y * 80 // height, 245 - x * 60 // width))
        rows.append(bytes(row))
    raw = zlib.compress(b"".join(rows), 9)

    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", raw) + chunk(b"IEND", b"")


PROBES = ("zocket-check-", "zocket-live-", "zocket edit check", "zocket delete probe")


def remove_probes(admin, room_id: str) -> None:
    """Deletes messages the zocket checks post, so screenshots stay comparable."""
    body = request("GET", f"/api/v1/channels.history?roomId={room_id}&count=200", auth=admin)
    for message in body.get("messages") or []:
        if (message.get("msg") or "").startswith(PROBES):
            request("POST", "/api/v1/chat.delete", {"roomId": room_id, "msgId": message["_id"]}, admin)


def office(admin) -> None:
    for key, value in SETTINGS.items():
        request("POST", f"/api/v1/settings/{key}", {"value": value}, admin)
    print("settings applied")
    request("POST", "/api/v1/users.setPreferences", {"userId": admin["userId"], "data": ADMIN_PREFERENCES}, admin)
    print("admin preferences applied")

    people = {}
    for username, name, email in PEOPLE:
        created = request(
            "POST",
            "/api/v1/users.create",
            {
                "username": username,
                "name": name,
                "email": email,
                "password": PEOPLE_PASS,
                "verified": True,
                "joinDefaultChannels": True,
            },
            admin,
        )
        if not created.get("already"):
            print(f"created user {username}")
        people[username] = login_as(username, PEOPLE_PASS)
    names = [username for username, _, _ in PEOPLE]

    zocket = ensure_room(admin, "c", "zocket", names)
    request("POST", "/api/v1/channels.setTopic", {"roomId": zocket["_id"], "topic": "ネイティブクライアントの開発"}, admin)
    request(
        "POST",
        "/api/v1/channels.setAnnouncement",
        {"roomId": zocket["_id"], "announcement": "金曜日 15:00 からリリース前レビューを行います。"},
        admin,
    )
    for username in names:
        request("POST", "/api/v1/channels.invite", {"roomId": zocket["_id"], "userId": people[username]["userId"]}, admin)

    notice = ensure_room(admin, "c", "お知らせ", names, readOnly=True)
    request("POST", "/api/v1/channels.setTopic", {"roomId": notice["_id"], "topic": "全社への連絡"}, admin)
    post_once(admin, "channels", notice["_id"], "年末年始の休業日は 12月29日〜1月3日 です。")

    archive = ensure_room(admin, "c", "archive-2025", ["sato"])
    if archive.get("_id"):
        post_once(admin, "channels", archive["_id"], "2025 年度のプロジェクトは終了しました。")
        request("POST", "/api/v1/channels.archive", {"roomId": archive["_id"]}, admin)

    for room in (zocket, {"_id": "GENERAL"}):
        remove_probes(admin, room["_id"])

    team = ensure_room(admin, "p", "開発チーム", ["yamada", "sato", "suzuki"])

    lines = [
        ("yamada", "おはようございます。今日のスタンドアップは 10 時からです。"),
        ("sato", "了解しました。資料を #zocket に置いておきます。"),
        ("suzuki", "ビルドは通りました。起動時間はまだ測っていません。"),
        ("tanaka", "日本語入力の下線がキャレットの位置に出るか、あとで確認します。\nこの行は少し長くして、折り返したときに選択とコピーができるかを見るための文章です。"),
        ("takahashi", "*太字* と _斜体_ と `code` が表示されるか見てください。"),
        ("yamada", "@admin 午後にレビューをお願いできますか？"),
    ]
    posted = []
    for username, text in lines:
        message = post_once(people[username], "channels", zocket["_id"], text)
        if message:
            posted.append(message)
    if posted:
        request("POST", "/api/v1/chat.react", {"messageId": posted[0]["_id"], "emoji": ":thumbsup:"}, people["sato"])
        request("POST", "/api/v1/chat.react", {"messageId": posted[0]["_id"], "emoji": ":thumbsup:"}, people["suzuki"])
        request("POST", "/api/v1/chat.react", {"messageId": posted[1]["_id"], "emoji": ":tada:"}, admin)
        request("POST", "/api/v1/chat.pinMessage", {"messageId": posted[2]["_id"]}, admin)
        request("POST", "/api/v1/chat.starMessage", {"messageId": posted[3]["_id"]}, admin)
    upload_once(people["sato"], "c", zocket["_id"], "screen.png", sample_png(), "image/png", "画面のイメージです")
    upload_once(
        people["suzuki"], "c", zocket["_id"], "build-log.txt", "cargo build --release\nFinished\n".encode(), "text/plain", ""
    )

    for username, text in [
        ("yamada", "来週の予定を共有します。"),
        ("sato", "了解です。"),
    ]:
        post_once(people[username], "groups", team["_id"], text)

    for username, text in [
        ("yamada", "資料を確認しました。ありがとうございます。"),
        ("sato", "明日の会議は 14 時からに変更になりました。"),
    ]:
        dm = request("POST", "/api/v1/im.create", {"username": ADMIN_USER}, people[username]).get("room") or {}
        if dm.get("_id"):
            post_once(people[username], "im", dm["_id"], text)
    print("office seed done")


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as exc:  # noqa: BLE001 - top-level CLI report
        print(f"seed failed: {exc}", file=sys.stderr)
        raise SystemExit(1)
