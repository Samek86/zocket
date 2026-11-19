#!/usr/bin/env python3
"""Extract the Rocket.Chat 0.74.3 protocol surface from a source checkout.

The checkout is not vendored. Point --source at a clean tree of tag 0.74.3
(https://github.com/RocketChat/Rocket.Chat/tree/0.74.3) and re-run:

    python3 tools/extract_protocol_0743.py \\
        --source /tmp/Rocket.Chat \\
        --out docs/protocol-0.74.3.md

Hand-written notes live in tools/protocol-0.74.3.notes.md and are spliced
into the generated document so a re-run does not drop them.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

HTTP_METHODS = ("get", "post", "put", "delete", "patch", "head")
SKIP_DIR_NAMES = {
    "node_modules",
    "tests",
    ".meteor",
    "vendor",
    "public",
}
SKIP_FILES = {
    "rocket-livechat.js",
    "lame.min.js",
    "tap_i18next-1.7.3.js",
    "jscolor.js",
}

NOTIFY_EVENT_INDEX = {
    "notifyAll": 0,
    "notifyLogged": 0,
    "notifyAllInThisInstance": 0,
    "notifyLoggedInThisInstance": 0,
    "notifyRoom": 1,
    "notifyUser": 1,
    "notifyUsersOfRoom": 1,
    "notifyRoomInThisInstance": 1,
    "notifyUserInThisInstance": 1,
    "onAll": 0,
    "onLogged": 0,
    "onUser": 0,
    "onRoom": 1,
}

STREAMER_CLASSES = {"Streamer", "MessageStream", "RoomStreamer"}


def skip_string(text: str, i: int) -> int:
    quote = text[i]
    i += 1
    n = len(text)
    while i < n:
        c = text[i]
        if c == "\\":
            i += 2
            continue
        if c == quote:
            return i + 1
        if c == "\n" and quote != "`":
            return i
        i += 1
    return n


def regex_likely(text: str, i: int) -> bool:
    """True when a '/' at i is more likely a regex literal than division."""
    j = i - 1
    while j >= 0 and text[j] in " \t\r\n":
        j -= 1
    if j < 0:
        return True
    c = text[j]
    if c in ")]}":
        return False
    if c.isalnum() or c in "$_":
        # keywords that can precede a regex
        k = j
        while k >= 0 and (text[k].isalnum() or text[k] in "$_"):
            k -= 1
        word = text[k + 1 : j + 1]
        return word in {
            "return",
            "throw",
            "case",
            "typeof",
            "void",
            "delete",
            "in",
            "of",
            "do",
            "else",
            "yield",
            "await",
            "new",
        }
    return True


def skip_regex(text: str, i: int) -> int:
    i += 1
    n = len(text)
    in_class = False
    while i < n:
        c = text[i]
        if c == "\\":
            i += 2
            continue
        if c == "[":
            in_class = True
        elif c == "]":
            in_class = False
        elif c == "/" and not in_class:
            i += 1
            while i < n and text[i].isalpha():
                i += 1
            return i
        elif c == "\n":
            return i
        i += 1
    return n


def skip_balanced(text: str, i: int) -> int:
    """i points at an opening (, {, or [. Return the index just past the match."""
    pairs = {"(": ")", "{": "}", "[": "]"}
    opener = text[i]
    closer = pairs[opener]
    depth = 0
    n = len(text)
    while i < n:
        c = text[i]
        nxt = text[i + 1] if i + 1 < n else ""
        if c == "/" and nxt == "/":
            nl = text.find("\n", i)
            i = n if nl < 0 else nl
            continue
        if c == "/" and nxt == "*":
            end = text.find("*/", i + 2)
            i = n if end < 0 else end + 2
            continue
        if c in "\"'":
            i = skip_string(text, i)
            continue
        if c == "`":
            i = skip_template(text, i)
            continue
        if c == "/" and regex_likely(text, i):
            i = skip_regex(text, i)
            continue
        if c == opener:
            depth += 1
        elif c == closer:
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    return n


def skip_template(text: str, i: int) -> int:
    assert text[i] == "`"
    i += 1
    n = len(text)
    while i < n:
        c = text[i]
        if c == "\\":
            i += 2
            continue
        if c == "`":
            return i + 1
        if c == "$" and i + 1 < n and text[i + 1] == "{":
            i = skip_balanced(text, i + 1)
            continue
        i += 1
    return n


def mask_non_code(text: str) -> str:
    """Same-length copy with comments, strings, templates, and regexes blanked."""
    out = list(text)
    i = 0
    n = len(text)

    def blank(a: int, b: int) -> None:
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        c = text[i]
        nxt = text[i + 1] if i + 1 < n else ""
        if c == "/" and nxt == "/":
            j = text.find("\n", i)
            j = n if j < 0 else j
            blank(i, j)
            i = j
            continue
        if c == "/" and nxt == "*":
            j = text.find("*/", i + 2)
            end = n if j < 0 else j + 2
            blank(i, end)
            i = end
            continue
        if c in "\"'":
            j = skip_string(text, i)
            blank(i, j)
            i = j
            continue
        if c == "`":
            j = skip_template(text, i)
            blank(i, j)
            i = j
            continue
        if c == "/" and regex_likely(text, i):
            j = skip_regex(text, i)
            blank(i, j)
            i = j
            continue
        i += 1
    return "".join(out)


def line_of(text: str, index: int) -> int:
    return text.count("\n", 0, index) + 1


def rel_posix(path: Path, root: Path) -> str:
    return path.relative_to(root).as_posix()


def iter_js_files(root: Path):
    for path in root.rglob("*.js"):
        if any(part in SKIP_DIR_NAMES for part in path.parts):
            continue
        if path.name in SKIP_FILES or path.name.endswith(".min.js"):
            continue
        if path.name.endswith(".tests.js") or path.name.endswith(".mocks.js"):
            continue
        yield path


def side_of(rel: str) -> str:
    parts = rel.split("/")
    if "client" in parts:
        return "client"
    if "server" in parts or parts[0] == "server":
        return "server"
    return "shared"


def is_client_file(rel: str) -> bool:
    return side_of(rel) == "client" or rel.startswith("client/")


def split_top_level(src: str, sep: str = ",") -> list[str]:
    parts: list[str] = []
    start = 0
    i = 0
    n = len(src)
    depth_paren = depth_brace = depth_brack = 0
    while i < n:
        c = src[i]
        nxt = src[i + 1] if i + 1 < n else ""
        if c == "/" and nxt == "/":
            nl = src.find("\n", i)
            i = n if nl < 0 else nl
            continue
        if c == "/" and nxt == "*":
            end = src.find("*/", i + 2)
            i = n if end < 0 else end + 2
            continue
        if c in "\"'":
            i = skip_string(src, i)
            continue
        if c == "`":
            i = skip_template(src, i)
            continue
        if c == "/" and regex_likely(src, i):
            i = skip_regex(src, i)
            continue
        if c == "(":
            depth_paren += 1
        elif c == ")":
            depth_paren -= 1
        elif c == "{":
            depth_brace += 1
        elif c == "}":
            depth_brace -= 1
        elif c == "[":
            depth_brack += 1
        elif c == "]":
            depth_brack -= 1
        elif c == sep and depth_paren == depth_brace == depth_brack == 0:
            parts.append(src[start:i])
            start = i + 1
        i += 1
    parts.append(src[start:])
    return parts


def parse_string_literal(src: str) -> str | None:
    src = src.strip()
    if len(src) >= 2 and src[0] in "\"'" and src[-1] == src[0]:
        body = src[1:-1]
        body = body.replace("\\'", "'").replace('\\"', '"').replace("\\n", " ")
        return body
    return None


def parse_route_names(arg: str) -> list[str] | None:
    arg = arg.strip()
    literal = parse_string_literal(arg)
    if literal is not None:
        return [literal]
    if arg.startswith("["):
        end = arg.rfind("]")
        if end < 0:
            return None
        names = []
        for part in split_top_level(arg[1:end]):
            name = parse_string_literal(part)
            if name is None:
                return None
            names.append(name)
        return names
    return None


def object_keys_at_depth1(src: str) -> list[tuple[str, str]]:
    """Return (key, value_source) for each property of an object literal."""
    src = src.strip()
    if not src.startswith("{"):
        return []
    # drop the wrapping braces; the caller passes the inside OR the whole object
    if src.endswith("}"):
        inner = src[1:-1]
    else:
        inner = src[1:]
    props = []
    for part in split_top_level(inner):
        part_strip = part.strip()
        if not part_strip:
            continue
        key, value = split_property(part_strip)
        if key is not None:
            props.append((key, value))
    return props


def split_property(part: str) -> tuple[str | None, str]:
    """Split a single object property into key and the remainder (including the value)."""
    part = part.strip()
    if not part:
        return None, ""
    if part[0] in "\"'":
        i = skip_string(part, 0)
        key = parse_string_literal(part[:i])
        rest = part[i:].lstrip()
        if rest.startswith(":"):
            return key, rest[1:].strip()
        if rest.startswith("("):
            return key, rest
        return None, ""
    # identifier or method shorthand
    m = re.match(r"[A-Za-z_$][\w$]*", part)
    if not m:
        return None, ""
    key = m.group(0)
    rest = part[m.end() :].lstrip()
    if key == "async":
        named = re.match(r"[A-Za-z_$][\w$]*", rest)
        if named:
            after = rest[named.end() :].lstrip()
            if after.startswith("(") or after.startswith(":"):
                key = named.group(0)
                rest = after
    if rest.startswith(":"):
        return key, rest[1:].strip()
    if rest.startswith("("):
        return key, rest
    return None, ""


def function_params_and_body(value: str) -> tuple[str, str]:
    """From a function value, return (param list text, body text)."""
    value = value.strip()
    if value.startswith("async "):
        value = value[6:].lstrip()
    if value.startswith("function"):
        value = value[len("function") :].lstrip()
        # optional name
        m = re.match(r"[A-Za-z_$][\w$]*", value)
        if m:
            value = value[m.end() :].lstrip()
    if not value.startswith("("):
        return "", ""
    end = skip_balanced(value, 0)
    params = value[1 : end - 1].strip()
    rest = value[end:].lstrip()
    if rest.startswith("=>"):
        rest = rest[2:].lstrip()
    if rest.startswith("{"):
        body_end = skip_balanced(rest, 0)
        return params, rest[1 : body_end - 1]
    return params, ""


def format_params(params: str) -> str:
    params = re.sub(r"\s+", " ", params).strip()
    if not params:
        return "()"
    bits = []
    for part in split_top_level(params):
        bit = re.sub(r"\s+", " ", part).strip()
        if bit:
            bits.append(bit)
    return "(" + ", ".join(bits) + ")"


def extract_checks(body: str) -> list[str]:
    found = []
    i = 0
    while True:
        j = body.find("check(", i)
        if j < 0:
            break
        # avoid this.check or foo.check by requiring a boundary
        if j > 0 and (body[j - 1].isalnum() or body[j - 1] in "$_."):
            i = j + 6
            continue
        end = skip_balanced(body, j + 5)
        inner = body[j + 6 : end - 1]
        parts = split_top_level(inner)
        if len(parts) >= 2:
            name = re.sub(r"\s+", " ", parts[0]).strip()
            typ = re.sub(r"\s+", " ", parts[1]).strip()
            if len(typ) > 80:
                typ = typ[:77] + "..."
            found.append(f"{name}: {typ}")
        i = end
    # unique, keep order
    seen = set()
    out = []
    for item in found:
        if item not in seen:
            seen.add(item)
            out.append(item)
    return out[:8]


def dotted_names(body: str, root: str) -> list[str]:
    names = re.findall(rf"{re.escape(root)}\.([A-Za-z_][\w]*)", body)
    names += re.findall(rf"{re.escape(root)}\[\s*['\"]([^'\"]+)['\"]\s*\]", body)
    # destructure: const { a, b: c } = this.bodyParams
    for m in re.finditer(
        r"(?:const|let|var)\s*\{([^}]+)\}\s*=\s*" + re.escape(root) + r"\b",
        body,
    ):
        for piece in m.group(1).split(","):
            piece = piece.strip()
            if not piece:
                continue
            name = piece.split(":")[0].strip()
            name = name.lstrip(".")
            if re.match(r"[A-Za-z_][\w]*$", name):
                names.append(name)
    seen = set()
    out = []
    for name in names:
        if name not in seen:
            seen.add(name)
            out.append(name)
    return out


def check_schema_keys(body: str, root: str) -> list[str]:
    keys = []
    needle = f"check({root}"
    # also check( this.bodyParams with spaces
    for m in re.finditer(r"check\(\s*" + re.escape(root) + r"\s*,", body):
        # find the second argument's object
        comma = body.find(",", m.start())
        if comma < 0:
            continue
        k = comma + 1
        while k < len(body) and body[k] in " \t\r\n":
            k += 1
        if k < len(body) and body[k] == "{":
            end = skip_balanced(body, k)
            obj = body[k:end]
            for key, _value in object_keys_at_depth1(obj):
                keys.append(key)
    seen = set()
    out = []
    for key in keys:
        if key not in seen:
            seen.add(key)
            out.append(key)
    return out


def uniq(items: list[str]) -> list[str]:
    seen = set()
    out = []
    for item in items:
        if item not in seen:
            seen.add(item)
            out.append(item)
    return out


def key_params(route: str, body: str) -> str:
    bits = []
    path_params = re.findall(r":([A-Za-z_][\w]*)", route)
    if path_params:
        bits.append("path: " + ", ".join(path_params))
    body_names = uniq(dotted_names(body, "this.bodyParams") + dotted_names(body, "bodyParams"))
    body_names += [k for k in check_schema_keys(body, "this.bodyParams") if k not in body_names]
    query_names = uniq(dotted_names(body, "this.queryParams") + dotted_names(body, "queryParams"))
    query_names += [k for k in check_schema_keys(body, "this.queryParams") if k not in query_names]
    url_names = uniq(dotted_names(body, "this.urlParams") + dotted_names(body, "urlParams"))
    if "this.requestParams()" in body or "requestParams()" in body:
        bits.append("requestParams()")
    if "getUserFromParams" in body:
        bits.append("userId|username|user")
    if "getPaginationItems" in body:
        bits.append("count, offset")
    if "findChannelByIdOrName" in body or "findPrivateGroupByIdOrName" in body:
        bits.append("roomId|roomName")
    if body_names:
        bits.append("body: " + ", ".join(body_names[:12]))
    if query_names:
        bits.append("query: " + ", ".join(query_names[:12]))
    if url_names:
        extra = [n for n in url_names if n not in path_params]
        if extra:
            bits.append("url: " + ", ".join(extra[:8]))
    return "; ".join(bits) if bits else "—"


def auth_flag(options_src: str | None) -> str:
    if not options_src:
        return "no"
    m = re.search(r"authRequired\s*:\s*(true|false)", options_src)
    if not m:
        return "no"
    return "yes" if m.group(1) == "true" else "no"


def permissions_flag(options_src: str | None) -> str:
    if not options_src:
        return ""
    m = re.search(r"permissionsRequired\s*:\s*\[(.*?)\]", options_src, re.S)
    if not m:
        return ""
    names = re.findall(r"['\"]([^'\"]+)['\"]", m.group(1))
    return ", ".join(names)


def deprecated_flag(prefix: str, body: str) -> str:
    window = (prefix + body)[-800:]
    if "deprecationWarning" in body or re.search(r"deprecat", window, re.I):
        return "yes"
    return ""


def classify_route(receiver: str, rel: str) -> str | None:
    if receiver.endswith(".v1") or receiver == "v1":
        return "v1"
    if receiver.endswith(".default") or receiver == "default":
        return "default"
    if receiver == "this" and rel == "packages/rocketchat-api/server/api.js":
        return "builtin"
    if receiver in {"this.api", "api"} and "rocketchat-apps" in rel:
        return "apps"
    if receiver in {"Api", "api"} and "rocketchat-integrations" in rel:
        return "hooks"
    if receiver == "super":
        return None
    return "other"


def parse_call_args(text: str, paren_index: int) -> list[str] | None:
    """paren_index points at '(' of a call. Return top-level argument sources."""
    end = skip_balanced(text, paren_index)
    inner = text[paren_index + 1 : end - 1]
    return split_top_level(inner)


def receiver_before(text: str, name_index: int) -> str:
    """name_index points at the callee identifier. Walk back over `.ident` chain."""
    i = name_index - 1
    while i >= 0 and text[i] in " \t\r\n":
        i -= 1
    if i < 0 or text[i] != ".":
        return ""
    end = i  # exclusive, at the dot
    i -= 1
    while i >= 0 and text[i] in " \t\r\n":
        i -= 1
    start = i + 1
    while i >= 0 and (text[i].isalnum() or text[i] in "._$"):
        i -= 1
    return text[i + 1 : start].strip()


def find_member_calls(masked: str, original: str, name: str):
    """Yield (receiver, paren_index, line) for `.name(` in code."""
    needle = "." + name + "("
    start = 0
    while True:
        j = masked.find(needle, start)
        if j < 0:
            return
        # identifier starts after the dot
        name_index = j + 1
        paren = j + len(needle) - 1
        receiver = receiver_before(original, name_index)
        yield receiver, paren, line_of(original, j)
        start = j + len(needle)


def git_describe(source: Path) -> tuple[str, str]:
    try:
        commit = subprocess.check_output(
            ["git", "-C", str(source), "rev-parse", "HEAD"], text=True
        ).strip()
        tag = subprocess.check_output(
            ["git", "-C", str(source), "describe", "--tags", "--exact-match"],
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        return "unknown", "unknown"
    return tag, commit


def cell(value: str) -> str:
    value = value.replace("|", "\\|").replace("\n", " ")
    value = re.sub(r"\s+", " ", value).strip()
    return value or "—"


def md_table(headers: list[str], rows: list[list[str]]) -> str:
    lines = ["| " + " | ".join(headers) + " |", "| " + " | ".join("---" for _ in headers) + " |"]
    for row in rows:
        lines.append("| " + " | ".join(cell(col) for col in row) + " |")
    return "\n".join(lines)


def extract(source: Path) -> dict:
    routes = []
    methods = []
    publications = []
    streamers = []
    events = []
    client_calls = defaultdict(list)
    client_subs = defaultdict(list)
    client_rest = []
    login_handlers = []
    http_mounts = []
    helper_calls = defaultdict(list)

    for path in iter_js_files(source):
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        rel = rel_posix(path, source)
        masked = mask_non_code(text)

        for receiver, paren, line in find_member_calls(masked, text, "addRoute"):
            kind = classify_route(receiver, rel)
            if kind is None:
                continue
            args = parse_call_args(text, paren)
            if not args:
                continue
            names = parse_route_names(args[0])
            if not names:
                continue
            options_src = None
            endpoints_src = None
            if len(args) >= 2:
                second = args[1].strip()
                if second.startswith("{") and re.search(
                    r"\b(authRequired|permissionsRequired|rateLimiterOptions)\b", second
                ):
                    options_src = second
                    if len(args) >= 3:
                        endpoints_src = args[2].strip()
                else:
                    endpoints_src = second
            http_map = {}
            if endpoints_src and endpoints_src.startswith("{"):
                for key, value in object_keys_at_depth1(endpoints_src):
                    if key in HTTP_METHODS:
                        _params, body = function_params_and_body(value)
                        http_map[key] = body
            if not http_map:
                http_map["(unparsed)"] = endpoints_src or ""
            prefix = text[max(0, paren - 400) : paren]
            for route_name in names:
                for http_method, body in http_map.items():
                    routes.append(
                        {
                            "kind": kind,
                            "http": http_method.upper(),
                            "route": route_name,
                            "auth": auth_flag(options_src),
                            "permissions": permissions_flag(options_src),
                            "params": key_params(route_name, body or ""),
                            "deprecated": deprecated_flag(prefix, body or ""),
                            "source": f"{rel}:{line}",
                        }
                    )

        for _receiver, paren, line in find_member_calls(masked, text, "methods"):
            # only Meteor.methods
            name_index = text.rfind("methods", 0, paren + 1)
            receiver = receiver_before(text, name_index)
            if receiver != "Meteor":
                continue
            args = parse_call_args(text, paren)
            if not args or not args[0].strip().startswith("{"):
                continue
            for key, value in object_keys_at_depth1(args[0]):
                params, body = function_params_and_body(value)
                checks = extract_checks(body)
                methods.append(
                    {
                        "name": key,
                        "params": format_params(params),
                        "checks": "; ".join(checks),
                        "source": f"{rel}:{line}",
                        "side": side_of(rel),
                    }
                )

        for _receiver, paren, line in find_member_calls(masked, text, "publish"):
            name_index = text.rfind("publish", 0, paren + 1)
            receiver = receiver_before(text, name_index)
            if receiver != "Meteor":
                continue
            args = parse_call_args(text, paren)
            if not args:
                continue
            first = args[0].strip()
            pub_name = parse_string_literal(first)
            if pub_name is None:
                continue
            params = ""
            if len(args) >= 2:
                params, _body = function_params_and_body(args[1])
            publications.append(
                {
                    "name": pub_name,
                    "params": format_params(params),
                    "source": f"{rel}:{line}",
                }
            )

        # new Meteor.Streamer('name') / new MessageStream('name') / new RoomStreamer('name')
        for m in re.finditer(r"\bnew\s+(?:Meteor\.)?([A-Za-z_][\w]*)\s*\(", masked):
            cls = m.group(1)
            if cls not in STREAMER_CLASSES:
                continue
            paren = masked.find("(", m.start())
            args = parse_call_args(text, paren)
            if not args:
                continue
            stream_name = parse_string_literal(args[0])
            if not stream_name:
                continue
            streamers.append(
                {
                    "class": cls,
                    "name": stream_name,
                    "ddp": f"stream-{stream_name}",
                    "source": f"{rel}:{line_of(text, m.start())}",
                    "side": side_of(rel),
                }
            )

        for fname, index in NOTIFY_EVENT_INDEX.items():
            for receiver, paren, line in find_member_calls(masked, text, fname):
                if not receiver:
                    continue
                args = parse_call_args(text, paren)
                if not args or len(args) <= index:
                    continue
                event = parse_string_literal(args[index].strip())
                if event is None:
                    event = re.sub(r"\s+", " ", args[index]).strip()
                    if len(event) > 60:
                        event = event[:57] + "..."
                    event = f"<{event}>"
                events.append(
                    {
                        "helper": fname,
                        "receiver": receiver,
                        "event": event,
                        "source": f"{rel}:{line}",
                        "side": side_of(rel),
                    }
                )

        for _receiver, paren, line in find_member_calls(masked, text, "registerLoginHandler"):
            args = parse_call_args(text, paren)
            if not args:
                continue
            handler = parse_string_literal(args[0].strip()) or "(anonymous)"
            login_handlers.append({"name": handler, "source": f"{rel}:{line}"})

        for m in re.finditer(
            r"""(?:connectHandlers\.use|RoutePolicy\.declare|graphQLServer\.use|\.use)\(\s*(['"])(/[^'"]+)\1""",
            masked,
        ):
            # The path was blanked in masked. Re-read from original via the same span.
            # Easier: search original with a regex that still works because we only
            # need the literal, and mask replaced it with spaces. Use original.
            pass

        for m in re.finditer(
            r"""(?:connectHandlers\.use|RoutePolicy\.declare|graphQLServer\.use)\(\s*(['"])(/[^'"]+)\1""",
            text,
        ):
            http_mounts.append(
                {"path": m.group(2), "source": f"{rel}:{line_of(text, m.start())}"}
            )
        for m in re.finditer(r"""apiPath\s*:\s*(['"])([^'"]+)\1""", text):
            http_mounts.append(
                {"path": m.group(2), "source": f"{rel}:{line_of(text, m.start())}"}
            )

        if is_client_file(rel):
            for _receiver, paren, line in find_member_calls(masked, text, "call"):
                recv = receiver_before(text, text.rfind("call", 0, paren + 1))
                if recv != "Meteor":
                    continue
                args = parse_call_args(text, paren)
                if not args:
                    continue
                method = parse_string_literal(args[0].strip())
                if method:
                    client_calls[method].append(f"{rel}:{line}")
            for _receiver, paren, line in find_member_calls(masked, text, "subscribe"):
                args = parse_call_args(text, paren)
                if not args:
                    continue
                sub = parse_string_literal(args[0].strip())
                if sub:
                    client_subs[sub].append(f"{rel}:{line}")
            for m in re.finditer(
                r"""RocketChat\.API\.v1\.(get|post|put|delete)\(\s*(['"])([^'"]+)\2""",
                text,
            ):
                client_rest.append(
                    {
                        "http": m.group(1).upper(),
                        "route": m.group(3),
                        "source": f"{rel}:{line_of(text, m.start())}",
                    }
                )
            if "meteor/rocketchat:ui-utils" in text:
                for m in re.finditer(r"""\bcall\(\s*(['"])([^'"]+)\1""", text):
                    helper_calls[m.group(2)].append(f"{rel}:{line_of(text, m.start())}")

    return {
        "routes": routes,
        "methods": methods,
        "publications": publications,
        "streamers": streamers,
        "events": events,
        "client_calls": client_calls,
        "client_subs": client_subs,
        "client_rest": client_rest,
        "login_handlers": login_handlers,
        "http_mounts": http_mounts,
        "helper_calls": helper_calls,
    }


def render(data: dict, source: Path, notes: str) -> str:
    tag, commit = git_describe(source)
    routes = data["routes"]
    v1 = [r for r in routes if r["kind"] in {"v1", "builtin"}]
    other = [r for r in routes if r["kind"] not in {"v1", "builtin"}]
    methods = data["methods"]
    pubs = data["publications"]
    streamers = data["streamers"]
    # unique stream ddp names
    stream_names = []
    seen_streams = set()
    for s in streamers:
        if s["ddp"] not in seen_streams:
            seen_streams.add(s["ddp"])
            stream_names.append(s)

    # event names grouped by helper family
    def family(helper: str) -> str:
        if helper.startswith("notifyAll") or helper == "onAll":
            return "stream-notify-all"
        if helper.startswith("notifyLogged") or helper == "onLogged":
            return "stream-notify-logged"
        if "Room" in helper and "User" not in helper:
            return "stream-notify-room"
        if helper == "notifyUsersOfRoom":
            return "stream-notify-room-users"
        if "User" in helper or helper == "onUser":
            return "stream-notify-user"
        return helper

    events_by_stream = defaultdict(list)
    for ev in data["events"]:
        events_by_stream[family(ev["helper"])].append(ev)

    lines = []
    a = lines.append
    a("# Rocket.Chat 0.74.3 protocol inventory")
    a("")
    a(
        f"Generated by `tools/extract_protocol_0743.py` from tag `{tag}` "
        f"(commit `{commit}`). Paths below are relative to that tree. "
        "The checkout is not vendored in zocket."
    )
    a("")
    a("Re-run:")
    a("")
    a("```")
    a("python3 tools/extract_protocol_0743.py \\")
    a("  --source /path/to/Rocket.Chat \\")
    a("  --out docs/protocol-0.74.3.md")
    a("```")
    a("")
    a("## Counts")
    a("")
    a(f"- REST API v1 endpoints (method + path): **{len(v1)}**")
    a(f"- Meteor methods: **{len(methods)}**")
    a(f"- Meteor publications: **{len(pubs)}**")
    a(f"- DDP stream names: **{len(stream_names)}**")
    a(f"- Notification/stream event sites: **{len(data['events'])}**")
    a(f"- Distinct `Meteor.call` names in client code: **{len(data['client_calls'])}**")
    a(f"- Client REST `RocketChat.API.v1.*` call sites: **{len(data['client_rest'])}**")
    a("")
    a("Login and logout are registered inside `API._initAuth` (`packages/rocketchat-api/server/api.js`) on every API instance, so they exist both as `/api/v1/login` and `/api/login` (and the same for logout). The v1 table includes them once. The unversioned copies are listed with the other non-v1 HTTP surfaces.")
    a("")
    a("## Hand annotations")
    a("")
    a(notes.strip())
    a("")
    a("## REST API v1")
    a("")
    a(
        "Auth is the route's `authRequired` flag. Authenticated calls send "
        "`X-Auth-Token` and `X-User-Id` (see `getUserAuth` in `packages/rocketchat-api/server/api.js`). "
        "Key params are names the handler reads from the body, query string, or path. "
        "A handler can accept more fields than this static pass sees."
    )
    a("")
    v1_rows = []
    for r in sorted(v1, key=lambda item: (item["route"], item["http"])):
        path = "/api/v1/" + r["route"].lstrip("/")
        v1_rows.append(
            [
                r["http"],
                path,
                r["auth"],
                r["permissions"] or "—",
                r["params"],
                r["deprecated"] or "—",
                r["source"],
            ]
        )
    a(
        md_table(
            ["Method", "Path", "Auth", "Permissions", "Key params", "Deprecated", "Source"],
            v1_rows,
        )
    )
    a("")
    a("## Other HTTP surfaces")
    a("")
    a(
        "These are not `/api/v1` routes. The official web client uses several of them "
        "(avatars, file download, OAuth/SAML/CAS redirects)."
    )
    a("")
    other_rows = []
    for r in sorted(other, key=lambda item: (item["kind"], item["route"], item["http"])):
        if r["kind"] == "default":
            path = "/api/" + r["route"].lstrip("/")
        elif r["kind"] == "apps":
            path = "/api/apps/" + r["route"].lstrip("/")
        elif r["kind"] == "hooks":
            path = "/hooks/" + r["route"].lstrip("/")
        else:
            path = r["route"]
        other_rows.append(
            [r["kind"], r["http"], path, r["auth"], r["params"], r["source"]]
        )
    # builtin routes also mounted on the unversioned API
    for r in v1:
        if r["kind"] != "builtin":
            continue
        other_rows.append(
            [
                "default (same handler)",
                r["http"],
                "/api/" + r["route"].lstrip("/"),
                r["auth"],
                r["params"],
                r["source"],
            ]
        )
    seen_mounts = set()
    for mount in data["http_mounts"]:
        key = (mount["path"], mount["source"])
        if key in seen_mounts:
            continue
        seen_mounts.add(key)
        other_rows.append(["mount", "HTTP", mount["path"], "—", "—", mount["source"]])
    a(md_table(["Kind", "Method", "Path", "Auth", "Key params", "Source"], other_rows))
    a("")
    a("## Meteor methods")
    a("")
    a(
        "`check(...)` is included when the extractor can see a direct `check()` call in the method body. "
        "Client stubs and server implementations are both listed."
    )
    a("")
    method_rows = []
    for m in sorted(methods, key=lambda item: (item["name"], item["source"])):
        method_rows.append(
            [m["name"], m["params"], m["checks"] or "—", m["side"], m["source"]]
        )
    a(md_table(["Method", "Arguments", "check()", "Side", "Source"], method_rows))
    a("")
    a("## Publications")
    a("")
    a(
        "The room list and open-room history used by the 0.74.3 web client are methods "
        "(`rooms/get`, `subscriptions/get`, `loadHistory`), not these publications. "
        "Publications still back flextab lists, admin screens, roles, emoji, and livechat."
    )
    a("")
    pub_rows = [
        [p["name"], p["params"], p["source"]]
        for p in sorted(pubs, key=lambda item: item["name"])
    ]
    a(md_table(["Publication", "Arguments", "Source"], pub_rows))
    a("")
    a("## Streams")
    a("")
    a(
        "Rocket.Chat's `meteor-streamer` package exposes each streamer as a DDP subscription "
        "whose name is `stream-` plus the constructor argument. The event name is the second "
        "half of the subscription (for notify streams it is `{id}/{event}`)."
    )
    a("")
    stream_rows = [
        [s["ddp"], s["name"], s["class"], s["side"], s["source"]]
        for s in sorted(streamers, key=lambda item: (item["ddp"], item["source"]))
    ]
    a(md_table(["DDP name", "Streamer argument", "Class", "Side", "Source"], stream_rows))
    a("")
    a("### Event names")
    a("")
    a(
        "Literal event names passed to `Notifications.notify*` / `Notifications.on*`. "
        "A value in angle brackets is an expression, not a literal. "
        "`stream-room-messages` is not in this table: its event name is the room id "
        "(plus the server-only event `__my_messages__` in `server/stream/messages.js`)."
    )
    a("")
    for stream in sorted(events_by_stream):
        a(f"#### {stream}")
        a("")
        rows = []
        seen = set()
        for ev in sorted(events_by_stream[stream], key=lambda item: (item["event"], item["source"])):
            key = (ev["event"], ev["helper"], ev["source"])
            if key in seen:
                continue
            seen.add(key)
            rows.append([ev["event"], ev["helper"], ev["side"], ev["source"]])
        a(md_table(["Event", "Helper", "Side", "Source"], rows))
        a("")
    a("## Login handlers")
    a("")
    a(
        "These are `Accounts.registerLoginHandler` registrations in the 0.74.3 tree. "
        "Password login itself comes from Meteor `accounts-password` (not in this tree) "
        "and is described in the hand annotations."
    )
    a("")
    login_rows = [
        [h["name"], h["source"]]
        for h in sorted(data["login_handlers"], key=lambda item: item["source"])
    ]
    a(md_table(["Handler", "Source"], login_rows))
    a("")
    a("## What the 0.74.3 web client actually calls")
    a("")
    a(
        "The bundled web client (what desktop 2.17.11 loads) is a Meteor app. "
        "Almost every user action is a `Meteor.call` or a stream subscription. "
        "REST shows up in only a handful of call sites."
    )
    a("")
    a("### Client `Meteor.call` names")
    a("")
    call_rows = []
    for name, sites in sorted(data["client_calls"].items()):
        shown = ", ".join(sites[:4])
        if len(sites) > 4:
            shown += f" (+{len(sites) - 4})"
        call_rows.append([name, str(len(sites)), shown])
    a(md_table(["Method", "Sites", "Example sources"], call_rows))
    a("")
    a("### Client `call()` helper")
    a("")
    a(
        "`call` from `meteor/rocketchat:ui-utils` (`packages/rocketchat-ui-utils/client/lib/callMethod.js`) "
        "is a promise wrapper around `Meteor.call`. Sites below are in files that import that package."
    )
    a("")
    helper_rows = []
    for name, sites in sorted(data["helper_calls"].items()):
        helper_rows.append([name, ", ".join(sites[:4])])
    a(md_table(["Method", "Sources"], helper_rows or [["—", "—"]]))
    a("")
    a("### Client subscriptions")
    a("")
    sub_rows = []
    for name, sites in sorted(data["client_subs"].items()):
        shown = ", ".join(sites[:3])
        if len(sites) > 3:
            shown += f" (+{len(sites) - 3})"
        sub_rows.append([name, str(len(sites)), shown])
    a(md_table(["Name", "Sites", "Example sources"], sub_rows))
    a("")
    a("### Client REST calls")
    a("")
    if data["client_rest"]:
        rest_rows = [[r["http"], r["route"], r["source"]] for r in data["client_rest"]]
        a(md_table(["Method", "Route", "Source"], rest_rows))
    else:
        a("No `RocketChat.API.v1.get/post/put/delete` call sites were found in client code.")
    a("")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True, type=Path, help="Rocket.Chat checkout at tag 0.74.3")
    parser.add_argument("--out", required=True, type=Path, help="Markdown file to write")
    parser.add_argument(
        "--notes",
        type=Path,
        default=Path(__file__).resolve().parent / "protocol-0.74.3.notes.md",
        help="Hand annotations spliced into the document",
    )
    args = parser.parse_args()
    source = args.source.resolve()
    if not (source / "packages" / "rocketchat-api").is_dir():
        print(f"source does not look like Rocket.Chat: {source}", file=sys.stderr)
        return 2
    notes = args.notes.read_text(encoding="utf-8") if args.notes.is_file() else "_No hand annotations file found._"
    data = extract(source)
    text = render(data, source, notes)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(text, encoding="utf-8")
    v1 = [r for r in data["routes"] if r["kind"] in {"v1", "builtin"}]
    streams = {s["ddp"] for s in data["streamers"]}
    print(f"wrote {args.out}")
    print(f"REST v1 endpoints: {len(v1)}")
    print(f"Meteor methods: {len(data['methods'])}")
    print(f"Publications: {len(data['publications'])}")
    print(f"Streams: {len(streams)}")
    print(f"Client Meteor.call names: {len(data['client_calls'])}")
    print(f"Client REST sites: {len(data['client_rest'])}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
