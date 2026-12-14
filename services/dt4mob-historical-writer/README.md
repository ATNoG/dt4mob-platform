# dt4mob-historical-writer

Kafka consumer that reads Eclipse Ditto change events from one Kafka topic and writes them as rows into a TimescaleDB hypertable (`dittoevent`). It is the write side of the DT4Mob historical data extension. The read API is a separate service in this repository: see [`../dt4mob-historical-api/README.md`](../dt4mob-historical-api/README.md).

- Python >= 3.12 (`.python-version`)
- Package name in `pyproject.toml`: `data-writter`

## Data flow

1. `main.py` creates a `KafkaConsumer` (subscribes to `KAFKA_TOPIC`) and calls `consume()` with the `ditto_event_manager` singleton.
2. `KafkaConsumer.consume()` polls Kafka with a 1 s timeout, decodes the value as UTF-8 and parses JSON.
3. `parse_message()` (`src/services/MessageProcessor/message_processor.py`) turns the message into a `DittoEvent`.
4. Events are buffered in memory and written in one transaction when the buffer holds 500 events, or 5 s have passed since the last flush attempt. These are hardcoded defaults of `consume()`, not environment variables.
5. `DittoEventsManager.write_batch()` inserts the batch through SQLModel/SQLAlchemy.

On import, the service creates the `dittoevent` table and its hypertable (`create_all` plus an `after_create` hook).

## Topic format as parsed

The code needs a `/`-separated topic with at least six segments:

| Segment | Used for |
|---|---|
| 0 and 1 | `thing_id = "<seg0>:<seg1>"` (namespace and thing name) |
| 5 | `action`: `created`, `modified`, `deleted` or `merged` |

Segments 2 to 4 are ignored. Example: `org.dt4mob/vehicle-123/things/twin/events/modified` gives `thing_id = org.dt4mob:vehicle-123` and `action = modified`.

Other message fields:

- `path`, `revision`, `timestamp`: required. `timestamp` is not needed when the override header is valid.
- `value`: optional, defaults to `{}`.
- Header `dt4mob-historic-timestamp-override`: optional ISO-8601 string. If it parses, it replaces `timestamp`. If not, a warning is logged and `timestamp` is used.

A missing field or an unknown action raises inside `parse_message()`. The consumer logs the error and drops the message.

## Database

Table `dittoevent` (SQLModel default name):

| Column | Type | Notes |
|---|---|---|
| `time` | datetime | Primary key, part 1. Hypertable time column. |
| `index` | integer identity | Primary key, part 2 |
| `thing_id` | varchar | Indexed |
| `action` | enum `action_enum` | `modified`, `created`, `deleted`, `merged` |
| `revision` | integer | Nullable |
| `path` | varchar | Not null |
| `value` | jsonb | Payload |

Hypertable settings: 1-day chunks, compression enabled, segmented by `thing_id`, ordered by `time DESC`, compression policy after 7 days. The TimescaleDB extension must exist in the target database. The Helm cluster creates it.

## Configuration

Settings are read from environment variables or from `.env` in the working directory (`src/settings/`). Settings are built at import time, so a missing required variable stops startup.

Required, no default:

| Variable | Example |
|---|---|
| `KAFKA_BOOTSTRAP_SERVERS` | `kafka-bootstrap:9092` |
| `KAFKA_SECURITY_PROTOCOL` | `SSL` |
| `KAFKA_SSL_CA_LOCATION` | `/cluster-ca/ca.crt` |
| `KAFKA_SSL_CERTIFICATE_LOCATION` | `/certs/user.crt` |
| `KAFKA_SSL_KEY_LOCATION` | `/certs/user.key` |
| `KAFKA_CONSUMER_GROUP` | `<consumer-group>` |
| `KAFKA_TOPIC` | `<topic-name>` |
| `KAFKA_AUTO_OFFSET_RESET` | `latest` or `earliest` |
| `TIMESCALE_CONNECTION` | `postgresql://<user>:<password>@<host>:5432/<db>` |

Optional:

| Variable | Default | Notes |
|---|---|---|
| `LOG_LEVEL` | `INFO` | One of `CRITICAL`, `ERROR`, `WARNING`, `INFO`, `DEBUG` |
| `TIMESCALE_DATABASE_TIMEZONE` | `Europe/Lisbon` | Read into settings but not used by any code. It has no effect. |

Example `.env` (placeholders only, do not commit real values):

```
KAFKA_BOOTSTRAP_SERVERS=kafka-bootstrap:9092
KAFKA_SECURITY_PROTOCOL=SSL
KAFKA_SSL_CA_LOCATION=/certs/ca.crt
KAFKA_SSL_CERTIFICATE_LOCATION=/certs/user.crt
KAFKA_SSL_KEY_LOCATION=/certs/user.key
KAFKA_CONSUMER_GROUP=<consumer-group>
KAFKA_TOPIC=<topic-name>
KAFKA_AUTO_OFFSET_RESET=latest
TIMESCALE_CONNECTION=postgresql://<user>:<password>@<host>:5432/<db>
LOG_LEVEL=INFO
```

## Run locally

```bash
cd services/dt4mob-historical-writer
uv sync --locked
uv run main.py
```

## Docker

- `dockerfile`: Alpine edge, `uv sync --locked`.
- `dockerfile.prod`: the same, plus `ENV UV_NO_DEV=1`. `pyproject.toml` defines no dependency groups, so both images install the same packages.
- Both images need `librdkafka-dev` and `build-base` (installed in the Dockerfiles) and create an empty `/certs` directory.

```bash
docker build -f dockerfile -t dt4mob-historical-writer:dev .
docker run --env-file .env -v /path/to/certs:/certs:ro dt4mob-historical-writer:dev
```

Note: `.dockerignore` only excludes `Rust_Implementation`, so `COPY . .` copies a local `.env` into the image. Keep `.env` out of the build context.

## Helm

- Chart: `charts/dt4mob-historical` (under the platform root, `dt4mob-platform/charts/`).
- The umbrella chart `charts/dt4mob` includes it with `dt4mob-historical.enabled: false` by default (`charts/dt4mob/values.yaml`). Set it to `true` in your values file to deploy.
- The chart creates the writer Deployment and ConfigMap, a CloudNativePG cluster with TimescaleDB (image `timescale/timescaledb-ha`, PostgreSQL 18), an ImageCatalog, a Strimzi `KafkaTopic` (when `kafkaTopic.create` is true) and the companion API.
- Secrets the writer needs:
  - Kafka user secret, mounted at `/certs`, referenced by `writer.kafka.userSecretName`.
  - Cluster CA secret, mounted at `/cluster-ca`, referenced by `writer.kafka.trustSecretName`.
  - `TIMESCALE_CONNECTION` is read from the CloudNativePG secret `<fullname>-cluster-app`, key `uri`.
- Standalone rendering of `charts/dt4mob-historical` fails with `helm template` unless `writer.kafka.userSecretName`, `trustSecretName` and `kafkaTopic.name` are set (the template reads `.Values.kafkaTopic.name`, which the `kakfaTopic` typo leaves undefined). The chart's own `values.yaml` has the key typo `kakfaTopic` and the two secret names commented out. The umbrella chart's values use the correct keys and set both secrets.

## Logging

`LOG_LEVEL=DEBUG` also logs the full settings object at startup (`logging.debug(settings)`), which includes `TIMESCALE_CONNECTION` with its password. Do not use DEBUG with real credentials in shared logs.

## Documentation

- `USER_MANUAL_EN.md`: configuration and operations.
- `DEVELOPER_MANUAL_EN.md`: code walkthrough.
