# DT4MOB Garbage Collector

A batch job that deletes expired digital twins (things) from Eclipse Ditto.
It runs once per invocation, finds things whose `attributes/expiry_ts` is in
the past, sends a Ditto delete command for each one over WebSocket, and exits.
It is meant to run as a Kubernetes CronJob.

For operator documentation see [README_USER.md](README_USER.md). For developer
documentation see [README_DEV.md](README_DEV.md).

## How it decides what to delete

1. Connects to Ditto's WebSocket (`DITTO__API_URL` + `DITTO__BASE_WS_PATH`,
   converted to `ws`/`wss`) with a Bearer token obtained from the OIDC token
   endpoint (password grant).
2. Calls the Ditto search API `GET {DITTO__API_URL}{DITTO__BASE_API_PATH}/search/things`
   with `fields=thingId` and the filter:

   ```
   lt(attributes/expiry_ts,'<current UTC time, ISO 8601>')
   ```

   Pages are requested with `option=size(DITTO__SEARCH_SIZE),cursor(...)`. The
   search stops when no cursor is returned or when 500 thing ids have been
   collected in one call.
3. Each thing id becomes a Ditto Protocol envelope whose topic is
   `<namespace>/<name>/things/twin/commands/delete` and whose path is `/`.
4. Each envelope is sent over the WebSocket with a UUID `correlation-id`. The
   result is accepted when Ditto answers with status 200 or 204.

Things without an `expiry_ts` attribute are never matched.

## Configuration

Settings are read by pydantic-settings. Nested keys use `__` as delimiter and
there is no prefix. A `.env` file in the working directory is also read.

| Variable | Default | Notes |
| :--- | :--- | :--- |
| `LOG_LEVEL` | `INFO` | One of `CRITICAL`, `ERROR`, `WARNING`, `INFO`, `DEBUG`. `WARN` is not accepted. |
| `DITTO__API_URL` | `http://localhost:8080` | Must include the scheme, e.g. `http://ditto-gateway:8080`. |
| `DITTO__BASE_API_PATH` | `/api/2` | REST prefix. |
| `DITTO__BASE_WS_PATH` | `/ws/2` | WebSocket prefix. |
| `DITTO__SEARCH_SIZE` | `200` | Search page size. |
| `AUTH__TOKEN_ENDPOINT` | `https://localhost:8443/auth/realms/dt4mob/protocol/openid-connect/token` | OIDC token endpoint. |
| `AUTH__CLIENT_ID` | `ditto` | OIDC client id. |
| `AUTH__USERNAME` / `AUTH__USERNAME_FILE` | none | Exactly one is required. |
| `AUTH__PASSWORD` / `AUTH__PASSWORD_FILE` | none | Exactly one is required. |
| `AUTH__CA_CRT_FILE` | none | CA bundle for the token endpoint TLS. System trust is used if unset. |

Credential files are read verbatim (no whitespace stripping).

## Running locally with uv

Requires Python 3.13 and [uv](https://docs.astral.sh/uv/).

```bash
cd services/dt4mob-garbage-collector
uv sync --locked
DITTO__API_URL=http://localhost:8080 \
AUTH__TOKEN_ENDPOINT=https://keycloak.example/auth/realms/dt4mob/protocol/openid-connect/token \
AUTH__USERNAME=<user> \
AUTH__PASSWORD=<password> \
uv run main.py
```

Use a `.env` file or exported variables for real credentials. This service's `.gitignore` ignores `*.yaml` but not `.env`, so do not commit it.

## Running with Docker

```bash
docker build -t dt4mob-garbage-collector:latest .
docker run --env-file .env dt4mob-garbage-collector:latest
```

The image is based on `alpine:edge`, installs dependencies with
`uv sync --locked` and starts `uv run main.py`. The service directory has no
`.dockerignore`, so `COPY . .` also copies any local `.env`, `.venv` and
`.git` content into the image.

## Deployment with Helm

The standalone chart is `charts/dt4mob-garbage-collector/`. It renders a
CronJob (`config.schedule`, default `*/5 * * * *`, `concurrencyPolicy: Forbid`)
that runs the image with the variables above. Values of note:

- `image.repository`, `image.tag`, `image.imagePullPolicy`
- `config.schedule`, `config.logLevel`
- `config.ditto.apiUrl` (default `ditto-gateway:8080`, which has no scheme
  and does not work as-is; set e.g. `http://<release>-ditto-gateway:8080`)
- `config.auth.tokenEndpoint`
- `config.auth.username` and `config.auth.password` (the chart creates a Secret
  only if `existingSecret` is empty and a password is set), or
  `config.auth.existingSecret` pointing to a Secret with keys `username` and
  `password`
- `config.auth.caSecret`: Secret with key `ca.crt`, mounted for `AUTH__CA_CRT_FILE`

The umbrella chart `charts/dt4mob` includes this chart as a dependency, but it
is disabled by default: `dt4mob-garbage-collector.enabled: false` in
`charts/dt4mob/values.yaml` (line 105). To deploy it with the platform, set
`dt4mob-garbage-collector.enabled: true` in your values file, or pass
`--set dt4mob-garbage-collector.enabled=true`. In that case the umbrella points
`existingSecret` to `<release>-garbage-collector-credentials`, which the
Keycloak configuration job creates for the `garbage-collector` account, and
`caSecret` to `<release>-internal-keycloak-tls`.
