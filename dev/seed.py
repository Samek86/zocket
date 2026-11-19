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

    print("seed done")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as exc:  # noqa: BLE001 - top-level CLI report
        print(f"seed failed: {exc}", file=sys.stderr)
        raise SystemExit(1)
