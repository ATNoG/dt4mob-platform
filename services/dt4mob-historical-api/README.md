# dt4mob-historical-api

FastAPI REST service that reads (and, for writers, inserts and deletes) historical
Eclipse Ditto events stored in TimescaleDB. Events are written by
`dt4mob-historical-writer` (Kafka consumer); this service shares the same table
(`dittoevent`, a TimescaleDB hypertable) but runs as an independent process.

Authentication is Keycloak OIDC (bearer JWT). Access is controlled by roles in
the token's `resource_access[<client_id>].roles`.

## Endpoints

All routes require a bearer token. Public URL prefix is `/historic` (see
[Known issues](#known-issues)); locally the routes are served at the paths below.

| Method | Path | Role | Query / body parameters |
|---|---|---|---|
| GET | `/things` | read | `thing_id_prefix` (optional) |
| GET | `/events` | read | `since` (req), `until`, `thing_id_prefix`, `path_prefix`, `action` |
| GET | `/events/{thing_id}` | read | `since` (req), `until`, `action`, `path_prefix` |
| GET | `/events/{thing_id}/paths` | read | `since` (req), `until` |
| GET | `/events/projection/{thing_id}` | read | `json_path` (req), `since` (req), `until`, `path_prefix` |
| GET | `/events/time-buckets/{thing_id}` | read | `json_path`, `since`, `until` (all req), `bucket_minutes`, `agg_type` (`count`, `sum`, `avg`, `min`, `max`; default `count`), `path_prefix` |
| POST | `/events` | write | JSON body `{"events": [DittoEvent, ...]}`, returns 201 |
| DELETE | `/events/{thing_id}` | write | `since`, `until` (both req), returns 204 |

`action` values: `created`, `modified`, `deleted`, `merged`. Timestamps are ISO 8601.
`/` serves Swagger UI; `/static/*` serves its assets. Neither requires a token.

Example (placeholders):

```bash
curl -H "Authorization: Bearer <access-token>" \
  "http://localhost:8080/things?thing_id_prefix=<prefix>"

curl -H "Authorization: Bearer <access-token>" \
  "http://localhost:8080/events?since=2026-01-01T00:00:00&until=2026-01-02T00:00:00&action=modified"
```

## Configuration

Settings come from environment variables, and from a `.env` file read from the
**current working directory** (`app/settings`). Nested fields use `__`.

| Variable | Required | Default | Notes |
|---|---|---|---|
| `LOG_LEVEL` | no | `INFO` | `CRITICAL`, `ERROR`, `WARNING`, `INFO`, `DEBUG` |
| `AUTH__CLIENT_ID` | yes | | Keycloak client; roles are read from its `resource_access` entry |
| `AUTH__SERVER_URI` | yes | | Realm URI; trailing `/` is stripped |
| `AUTH__ISSUER` | yes | | Issuer string, or a list (passed as JSON) |
| `AUTH__AUDIENCE` | no | `account` | |
| `AUTH__SIGNATURE_CACHE_TTL` | no | `3600` | Seconds, positive integer |
| `AUTH__READ_ROLE` | no | `["historical-read"]` | JSON list |
| `AUTH__WRITE_ROLE` | no | `["historical-write"]` | JSON list |
| `TIMESCALE__CONNECTION` | yes | | `postgresql://...`; rewritten to `postgresql+psycopg://` |
| `TIMESCALE__DATABASE_TIMEZONE` | no | `Europe/Lisbon` | Defined but not read by the API code (writer only) |

When `app.database_engine` is imported (so the database must be reachable at import time) the app runs `SQLModel.metadata.create_all`, which creates the
`dittoevent` table and converts it to a hypertable. The TimescaleDB extension
must be available in the target database.

## Run locally

Requirements: Python 3.13+ (`.python-version`), [uv](https://docs.astral.sh/uv/),
a reachable TimescaleDB, and the Keycloak issuer.

```bash
cd services/dt4mob-historical-api
uv sync

# Put a .env with placeholders in app/ (the directory you run from):
#   AUTH__CLIENT_ID=<client-id>
#   AUTH__SERVER_URI=https://<keycloak-host>/realms/<realm>
#   AUTH__ISSUER=https://<keycloak-host>/realms/<realm>
#   TIMESCALE__CONNECTION=postgresql://<user>:<password>@<host>:5432/<db>

cd app
uv run fastapi dev main.py --port 8080
```

Why run from `app/`: `main.py` mounts `StaticFiles(directory="static")`, a path
relative to the process working directory. The assets are in `app/static`, so
starting from the service root will fail at import. The `.env` file is also
looked up in the working directory. This service's `.gitignore` does not ignore `.env`, so do not commit it.

## Docker

The image runs `fastapi run app/main.py` with working directory `/app`. The
Dockerfile copies `./app/static` to `/app/static`, so the relative mount resolves
(`dockerfile`).

```bash
cd services/dt4mob-historical-api
docker build -t dt4mob-historical-api -f dockerfile .

docker run -p 8080:8080 \
  -e AUTH__CLIENT_ID=<client-id> \
  -e AUTH__SERVER_URI=https://<keycloak-host>/realms/<realm> \
  -e AUTH__ISSUER=https://<keycloak-host>/realms/<realm> \
  -e TIMESCALE__CONNECTION=postgresql://<user>:<password>@<host>:5432/<db> \
  dt4mob-historical-api
```

Not run here (docker is not installed). Note that there is no `.dockerignore`,
so `COPY . /app` also copies any local `.env` and `.venv` into the image. Keep
secrets out of the build directory and pass them with `-e` at run time.

## Helm deployment

- Subchart: `charts/dt4mob-historical`. It deploys the API (Deployment and
  Service on port 8080), the writer (Deployment and ConfigMap), a CloudNativePG
  TimescaleDB `Cluster`, and a Strimzi `KafkaTopic`.
- Umbrella: `charts/dt4mob`. It depends on `dt4mob-historical` with condition
  `dt4mob-historical.enabled`, which is **`false` by default** in
  `charts/dt4mob/values.yaml`. Its ingress (`templates/historical-api-ingress.yaml`)
  routes `global.host` + `/historic` to the API Service.
- The API reads `TIMESCALE__CONNECTION` from the CNPG secret `<fullname>-cluster-app`
  (key `uri`).

Key values (subchart `values.yaml`):

- `images.api.repository` / `tag` (default `data-lake-api`, `latest`)
- `api.config.logLevel`, `api.config.auth.{clientId, serverUri, issuers, readRole, writeRole}`
- `api.extraEnv`, `api.volumes`, `api.volumeMounts`
- `timescale.instances`, `timescale.storage.{storageClass, size}`
- `kafkaTopic.{create, name, cluster}` (spelled `kakfaTopic` in this sub-chart's own `values.yaml`; the umbrella uses the correct key)
- `writer.kafka.{bootstrapServers, consumerGroup, autoOffsetReset, userSecretName, trustSecretName}`

Render check (no cluster needed):

```bash
helm template probe charts/dt4mob-historical \
  --set writer.kafka.userSecretName=<user-secret> \
  --set writer.kafka.trustSecretName=<ca-secret> \
  --set kafkaTopic.create=true --set kafkaTopic.name=<topic> --set kafkaTopic.cluster=<kafka-cluster>
```

Without the `writer.kafka.*Secret` and `kafkaTopic.*` values the standalone
render fails (verified with `helm template`).

## Manuals

- [DEVELOPER_MANUAL.en.md](./DEVELOPER_MANUAL.en.md): architecture and module details
- [USER_MANUAL.en.md](./USER_MANUAL.en.md): configuration and endpoint reference
