# dt4mob-controller

The dt4mob-controller is a Go service that runs in the DT4MOB Kubernetes cluster.
It watches Kubernetes Secrets, a ConfigMap and Service pods, and pushes the
resulting configuration into Eclipse Hono (device registry) and Eclipse Ditto
(connections and system-service policy). It does not define any CRDs and does
not create Kubernetes objects; it only reads them.

## What it does

- Watches the Secrets and ConfigMap named in its environment:
  - Kafka user TLS secret (client key pair; the code defaults are `tls.key` / `tls.crt`, the chart sets `user.key` / `user.crt`).
  - Kafka CA secret (`ca.crt`).
  - Tenant trust secret (`ca.crt`, the CA trusted for device/tenant certificates).
  - Ditto devops secret (`devops-password`).
  - Tenant ConfigMap (`tenant` key), which names the tenant.
- Waits at startup until the Hono device registry, Ditto gateway and Kafka
  Service pods are `Ready`.
- On every change (and every 5 s after a failed update, see Known issues) it:
  1. Creates or updates the Hono tenant on the device registry
     (`POST`/`PUT {REGISTRY_HOST}/v1/tenants/{tenant}`) with the trusted CA.
  2. Gets, fills in and `PUT`s the Ditto connection
     `hono-kafka-connection-for-<tenant>` (`{DITTO_HOST}/api/2/connections/...`).
     If it does not exist, the template `templates/hono_connection.tpl` is used.
  3. Does the same for `export-kafka-connection-for-<tenant>`, using
     `templates/export_connection.tpl`.
  4. Posts the system-service policy (`templates/system_service_policy.json`)
     through the Ditto devops piggyback API (`/devops/piggyback/policies`).
- After a failed update it keeps retrying every 5 s and panics (pod restart) if the 5th retry fails; the retry flag is not cleared by the timer branch (`main.go:363-372`), so it keeps calling `update()` every 5 s until the next watch event.

Connection updates set `ca`, client-cert `credentials`, `uri` (`ssl://<kafka>`)
and `validateCertificates: true`. The Ditto calls use Basic auth
(`devops:<password>`) over HTTP; the Hono device-registry tenant calls send no
Authorization header.

## Architecture

- `main.go`: entry point, Kubernetes client setup, watch loop and retry logic.
- `config/`: environment-variable configuration (`caarlos0/env`).
- `state/`: in-memory state (key pair, CA, trust CA, tenant, devops password,
  templates, system policy) and URL builders for Ditto/Hono.
- `utils/`: Service/Pod readiness wait, Secret/ConfigMap watch helpers, PEM
  encoding, HTTP error logging.
- `templates/`: embedded Ditto connection and policy templates (see below).

## Configuration

| Variable | Default | Notes |
|---|---|---|
| `LOG_LEVEL` | `info` | slog level |
| `TARGET_NAMESPACE` | pod namespace | read from the ServiceAccount file if unset |
| `TLS_SECRET_NAME` | required | Kafka user secret |
| `TLS_SECRET_KEY_SELECTOR` / `TLS_SECRET_CRT_SELECTOR` | `tls.key` / `tls.crt` | |
| `CA_SECRET_NAME` | = `TLS_SECRET_NAME` | Kafka CA secret |
| `CA_SECRET_SELECTOR` | `ca.crt` | |
| `DEVOPS_SECRET_NAME` | required | Ditto devops secret |
| `DEVOPS_SECRET_SELECTOR` | `devops-password` | |
| `DEVOPS_PIGGYBACK_TIMEOUT` | `10` | seconds |
| `TENANT_CONFIG_MAP_NAME` | required | |
| `TENANT_CONFIG_MAP_SELECTOR` | `tenant` | |
| `TENANT_TLS_TRUST_SECRET_NAME` | required | |
| `TENANT_TLS_TRUST_SECRET_SELECTOR` | `ca.crt` | |
| `REGISTRY_SERVICE` | required | Hono device registry Service (port `http`) |
| `REGISTRY_HOST` | `http://<REGISTRY_SERVICE>:<port>` | override |
| `DITTO_SERVICE` | required | Ditto gateway Service (port `http`) |
| `DITTO_HOST` | `http://<DITTO_SERVICE>:<port>` | override |
| `KAFKA_SERVICE` | required | Kafka bootstrap Service (port `tcp-clients`) |
| `DITTO_SYSTEM_SERVICE_POLICY_NAME` | `dt4mob.av.it.pt:system-service` | policy id |

## Templates folder

- `hono_connection.tpl`: Ditto Kafka connection for Hono (telemetry, events,
  command and command_response sources; command target).
- `export_connection.tpl`: Ditto Kafka connection that exports twin events to
  `exports-<tenant>`.
- `system_service_policy.json`: Ditto policy with `PLATFORM_OPERATOR`,
  `SYSTEM_SERVICE` and `VISUALIZER` entries, keyed to Keycloak role subjects
  (`keycloak:role:admin`, `keycloak:role:system-service`, `keycloak:role:visualizer`).
- `templates.go`: embeds the files above and provides the `quote` template function.

## Build and run

Local build and checks (Go 1.24, per `go.mod`):

```sh
cd services/dt4mob-controller
go vet ./...
go build -o dt4mob-controller .
go test -race ./...   # no _test.go files exist yet
```

Docker (multi-stage, distroless nonroot runtime):

```sh
docker build -t dt4mob-controller:local .
```

Running outside the cluster needs a kubeconfig with access to the namespace,
plus all `required` variables above pointing at existing resources. Not verified
at runtime.

## Deployment

- Chart: `charts/dt4mob-controller` (chart `0.1.0`), included as a dependency of
  the umbrella chart `charts/dt4mob`. Its values are set under the
  `dt4mob-controller` key in `charts/dt4mob/values.yaml`.
- Image: `image.repository` (`atnog-harbor.av.it.pt/dt4mob/dt4mob-controller`),
  `image.tag` (`latest` by default), `image.pullPolicy: Always`.
- Key values: `config.kafka.serviceName`, `config.kafka.tls.userSecretName`,
  `config.kafka.tls.CASecretName`, `config.hono.deviceRegistryServiceName`,
  `config.hono.tenant.tlsCASecretName`, `config.hono.tenant.configMapName`,
  `config.ditto.gatewayServiceName`, `config.ditto.devopsSecretName`.
- CI: `.github/workflows/build-controller.yml` builds and pushes the image;
  `.github/workflows/lint-controller.yml` runs golangci-lint v2.5 and tests.
- The chart does not set `LOG_LEVEL`, `TARGET_NAMESPACE` or the policy name.

## Required permissions

The chart creates a ServiceAccount and a namespaced Role/RoleBinding:

- `secrets`, `configmaps`: `watch`
- `pods`: `watch`
- `services`: `get`

No cluster-wide permissions. Not verified against a live cluster.

## Known issues

- Module path mismatch: `go.mod` and all imports use
  `github.com/ATNoG/dt4mob/dt4mob-controller`, while the repository is
  `ATNoG/dt4mob-platform` (the service lives under `services/dt4mob-controller`).
- The HTTP client sets `InsecureSkipVerify: true` for Ditto and Hono calls.
- Basic auth to Ditto is sent over plain HTTP by default (`http://` URLs).
- The `Dockerfile` runs `go test -v`, but there are no test files.
- Secret/ConfigMap watches are not re-established if the API server closes them.
- The HTTP client has no timeout. `updateHonoTenant` does not close response
  bodies on the create/update path.
- `pem.Decode` on the tenant trust certificate is not checked for nil, so a
  malformed trust secret causes a panic.
- Services without a port named `http`/`tcp-clients` cause a nil dereference.
- The user manual (`docs/user-manual/en/01-introduction.md`) describes the
  controller only at a high level; it omits the Hono tenant registration and the
  policy update.
