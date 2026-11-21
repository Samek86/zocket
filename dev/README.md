# Local Rocket.Chat 0.74.3

This stack is only for zocket development. The admin password is a throwaway local value. Do not point it at any other server, and do not reuse the password.

MongoDB **4.0** is the newest release server 0.74.3 supports (`HISTORY.md` lists 3.2, 3.4, 3.6, and 4.0). The compose file runs a single-node replica set named `rs0` so Meteor can tail the oplog. WiredTiger cache is capped at 0.25 GB.

## Start

Requires Docker Compose v2.

```bash
docker compose -f dev/docker-compose.yml up -d
```

Wait until the version endpoint answers. The first boot applies migrations.

```bash
curl -sS http://127.0.0.1:3000/api/info
```

Expected body: `{"version":"0.74.3"}` (admins who send auth headers also get a larger `info` object from `GET /api/info`).

## Accounts

Set by `dev/docker-compose.yml` when the database is empty:

| | |
| --- | --- |
| username | `admin` |
| password | `adminadmin` |
| email | `admin@localhost` |

`OVERWRITE_SETTING_Show_Setup_Wizard=completed` skips the setup wizard. The REST rate limit is raised so the seed script is not throttled at the default of 10 calls per minute.

Login:

```bash
curl -sS -X POST http://127.0.0.1:3000/api/v1/login \
  -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"adminadmin"}'
```

The response carries `data.userId` and `data.authToken`. Send those back as `X-User-Id` and `X-Auth-Token`.

## Seed

Creates user `tester` / `testertester`, channels `#zocket` and `#design`, private group `leadership`, a DM between admin and tester, and a few messages. `#general` already exists. Safe to run again.

```bash
python3 dev/seed.py
```

## Stop

```bash
docker compose -f dev/docker-compose.yml down
```

Add `-v` to delete the Mongo volume and start from an empty server the next time.
