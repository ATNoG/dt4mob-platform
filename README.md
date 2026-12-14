# DT4MOB Platform

This repository is the deployment and service repository of the DT4MOB platform,
a Digital Twins for Mobility system. It holds the Helm charts that deploy the
whole platform on Kubernetes (an umbrella chart plus one chart per component),
the source code of the custom services, the Openslice/Jsonnet definitions for
the supporting infrastructure, the Grafana/Kafka/Ditto dashboards, and the user
and programmer manuals. The platform is built on Eclipse Hono (device
ingestion), Eclipse Ditto (digital twins), Apache Kafka (Strimzi), MongoDB
(Percona operator) and TimescaleDB (historical data), with Keycloak for OIDC.

## Services

These are the five services in `services/`. The three historical/cleanup
services are **not deployed by default**: they are switched on with Helm values
(see [Enabling the optional components](#enabling-the-optional-components)).

| Service | Language | Purpose | README | Deployed by chart | Enabled by default? |
|---|---|---|---|---|---|
| dt4mob-controller | Go | Keeps the Hono tenant trust CA and the Ditto export/Hono connections and system-service policy in sync with the cluster secrets. | [services/dt4mob-controller/README.md](services/dt4mob-controller/README.md) | `charts/dt4mob-controller` (umbrella dependency) | Yes (no condition) |
| dt4mob-certificate-service | Go | HTTP API (`/certificates`, OIDC-protected) that issues device certificates signed by the tenant device CA. | [services/dt4mob-certificate-service/README.md](services/dt4mob-certificate-service/README.md) | `charts/dt4mob-certificate-service` (umbrella dependency) | Yes (no condition) |
| dt4mob-historical-writer | Python | Consumes Ditto event messages from Kafka and writes them to TimescaleDB. | [services/dt4mob-historical-writer/README.md](services/dt4mob-historical-writer/README.md) | `charts/dt4mob-historical` (writer deployment) | **No**: `dt4mob-historical.enabled: false` |
| dt4mob-historical-api | Python (FastAPI) | Read API over the historical events in TimescaleDB, protected by Keycloak roles (`historical-read` / `historical-write`). | [services/dt4mob-historical-api/README.md](services/dt4mob-historical-api/README.md) | `charts/dt4mob-historical` (api deployment and ingress) | **No**: `dt4mob-historical.enabled: false` |
| dt4mob-garbage-collector | Python | Run as a Kubernetes CronJob; deletes Ditto things whose `attributes/expiry_ts` is in the past, through the Ditto API. | [services/dt4mob-garbage-collector/README.md](services/dt4mob-garbage-collector/README.md) | `charts/dt4mob-garbage-collector` (CronJob) | **No**: `dt4mob-garbage-collector.enabled: false` |

Source paths: `services/<name>/`. The historical-writer and historical-api are
both deployed by the same `charts/dt4mob-historical` chart, which also creates
the Kafka topic and the TimescaleDB cluster. The Kafka user `<release>-historical-kafka-user` is created by the umbrella chart (`charts/dt4mob/templates/kafka/historical-kafka-user.yaml`), even when historical is disabled.

Image names differ from the service names: the historical-api image is `data-lake-api`, the historical-writer image is `data-gateway` and the garbage-collector image is `garbage-collector`.

## Repository layout

| Path | Contents |
|---|---|
| `charts/dt4mob/` | Umbrella Helm chart: `Chart.yaml` (dependencies), `values.yaml` (defaults), `templates/` (Kafka, Keycloak, Ditto, Hono secrets, ingress, dt4mob-site, ...), `README.md`, `permissions.json` |
| `charts/<component>/` | One sub-chart per component: `dt4mob-controller`, `dt4mob-certificate-service`, `dt4mob-historical`, `dt4mob-garbage-collector`, `dt4mob-ingress`, `dt4mob-level-ams-loader`, `dt4mob-viz`, `dt4mob-meteo-populator`, `dt4mob-data-bridge`, `dt4mob-texture-creation` |
| `services/` | Source code of the five custom services (see table above) |
| `openslice/services/` | Jsonnet/Kustomize definitions for Kafka, Kafka users, MongoDB, Hono, the certificate authority and the controller (`openslice/services/dt4mob-controller`), for deployment through Openslice |
| `images/keycloak-config/` | Dockerfile and `setup.sh` for the Keycloak realm/client configuration job |
| `dashboards/` | Grafana JSON dashboards for Ditto, Kafka, MongoDB and the historical data |
| `docs/` | `user-manual/` (en and pt), `programmmer-manual/` (metadata only, see note below), `template/` and `build-manual.sh` (Pandoc build to DOCX) |
| `.github/workflows/` | CI workflows (see below) |

## Architecture and data flow

The data flow below is read from the chart values and service code; it has not
been verified end to end on a running cluster.

1. Devices and partners send telemetry to the **Hono** protocol adapters
   (HTTP, MQTT, AMQP), exposed through the NGINX ingress (the adapters' ingress
   objects are off by default in `dt4mob-ingress`).
2. Hono forwards messages to **Kafka** (Strimzi cluster `dt4mob-kafka-cluster`).
3. **Ditto** consumes the Hono messages and keeps one digital twin per thing.
   Ditto state is stored in MongoDB (Percona PSMDB, `ditto` database).
4. The **dt4mob-controller** pushes the tenant CA, the Hono/export connections
   and the system-service policy to Hono and Ditto.
5. The **dt4mob-certificate-service** issues device certificates from the tenant
   CA secret for partners.
6. When enabled, the **historical-writer** reads Ditto events from a Kafka topic
   (`exports-<tenant>`) and writes them to **TimescaleDB** (CloudNativePG
   cluster); the **historical-api** reads them back over HTTP.
7. When enabled, the **garbage-collector** CronJob uses the Ditto API to remove
   expired/unused entities.

**Keycloak** provides OIDC for the certificate service, the historical API, the
Ditto gateway and the Grafana (viz) login. **Reloader** restarts workloads when
their secrets change.

## Prerequisites

Installed in the cluster **before** the chart (they are not part of the chart):

- Ingress NGINX Controller (other ingress controllers are not supported by the chart)
- cert-manager
- Strimzi Kafka operator
- Percona Operator for MongoDB
- CloudNativePG operator: required for every install, because the umbrella always
  renders a CNPG `Cluster` for Keycloak (`charts/dt4mob/templates/keycloak/cluster.yaml`)
  and not only for the historical components.
- SeaweedFS operator: required for every install, because the umbrella always
  renders a SeaweedFS `Bucket` (`charts/dt4mob/templates/public-bucket.yaml`, no
  condition). The user manual (`docs/user-manual/02-installation.md`) lists both
  operators and a `Seaweed` resource in the `seaweedfs` namespace.

Sizing from the user manual: at least 8 vCPU, 16 GiB RAM and 200 GiB storage
(the manual says this is a minimum for the full set of required components).
Storage class defaults to `local-path`.

Access to the Harbor registry `atnog-harbor.av.it.pt` is needed to pull images
(`atnog-harbor.av.it.pt/dt4mob/...`) and the OCI charts. Pull credentials are
supplied through `imagePullSecrets` (default `[]`). No credentials are stored in
this repository.

## Deploying with Helm

Namespace: `dt4mob` (the namespace may be changed; the release name should stay
`dt4mob`, because many secret names start with `dt4mob`).

Install from the published OCI chart (command from `charts/dt4mob/README.md`):

```sh
helm install --create-namespace --namespace dt4mob dt4mob \
  oci://atnog-harbor.av.it.pt/dt4mob/dt4mob
```

Or from a checkout of this repository (command from the user manual):

```sh
helm dependency build charts/dt4mob   # fetches the remote dependencies
helm install dt4mob --namespace dt4mob --create-namespace \
  --values values.yaml ./charts/dt4mob
```

Values that must be set (placeholder host shown):

```yaml
global:
  host: dt4mob.example.com          # public or internal domain for the platform
ditto:
  ingress:
    host: dt4mob.example.com
```

`global.host` is used for the Keycloak issuer
(`https://<host>/auth/realms/dt4mob`). The user manual also shows the Ditto
gateway OIDC issuer, which must match this value. The default `global.tenant` is
`test-tenant`.

### Enabling the optional components

The defaults in `charts/dt4mob/values.yaml` are:

- `dt4mob-historical.enabled: false` (line 58)
- `dt4mob-garbage-collector.enabled: false` (line 105)

Enable them at install or upgrade time:

```sh
helm upgrade --install dt4mob --namespace dt4mob \
  --set dt4mob-historical.enabled=true \
  --set dt4mob-garbage-collector.enabled=true \
  --values values.yaml ./charts/dt4mob
```

Notes:

- The historical chart creates a Kafka topic (`exports-test-tenant` by default),
  and a 3-instance TimescaleDB cluster (`timescale.instances: 3`, 10 Gi each).
  The Kafka user is created by the umbrella chart, not by this chart. Its values are in `charts/dt4mob-historical/values.yaml`
  (default `instances: 1` at the sub-chart level; the umbrella overrides it to 3).
- The garbage collector runs as a CronJob and reads its credentials from the
  secret `<release>-garbage-collector-credentials` (`config.auth.existingSecret`).
  This secret must exist before the job runs. It is created by the Keycloak config job (`images/keycloak-config/setup.sh`) when the garbage collector is enabled.
- Other sub-charts (`dt4mob-viz`, `dt4mob-level-ams-loader`,
  `dt4mob-meteo-populator`, `dt4mob-data-bridge`) are also disabled by default.
  `dt4mob-ingress` has no `condition` in `Chart.yaml`, so `dt4mob-ingress.enabled`
  has no effect; only its per-adapter ingresses (`http`, `amqp`, `mqtt`) are off
  by default.
  `dt4mob-texture-creation` is not listed in the umbrella `Chart.yaml`.
- `dt4mob-site` (the website) is enabled by default through templates, not a
  sub-chart.

## Umbrella chart dependencies

Pinned in `charts/dt4mob/Chart.yaml` and resolved in `Chart.lock`:

| Dependency | Version (Chart.yaml / Chart.lock) | Repository |
|---|---|---|
| hono | ~2.6.4 / 2.6.4 | `oci://atnog-harbor.av.it.pt/capucho` |
| ditto | ~4.1.0 / 4.1.0 | `oci://registry-1.docker.io/eclipse` |
| reloader | ~2.2.3 / 2.2.14 | `https://stakater.github.io/stakater-charts` |
| psmdb-db | 1.20.1 | `https://percona.github.io/percona-helm-charts/` |

Plus the local sub-charts (`file://../dt4mob-*`). The `dt4mob-viz` sub-chart
depends on Grafana from `oci://ghcr.io/grafana-community/helm-charts`.

Infrastructure rendered by the umbrella templates (not sub-charts): Kafka
(Strimzi CRs), Keycloak (StatefulSet, realm config job using
`atnog-harbor.av.it.pt/dt4mob/keycloak-config`), the ingress TLS issuer, and the
`dt4mob-site` website.

## Manuals

- User manual (Pandoc sources, English and Portuguese):
  `docs/user-manual/en/` and `docs/user-manual/pt/` (installation, operation).
- Programmer manual: `docs/programmmer-manual/` contains only `metadata.yaml`
  (the folder name is misspelled in the repository).

- Service manuals:
  - historical-api: `services/dt4mob-historical-api/USER_MANUAL.en.md`,
    `DEVELOPER_MANUAL.en.md` (and `.pt.md`)
  - historical-writer: `services/dt4mob-historical-writer/USER_MANUAL_EN.md`,
    `DEVELOPER_MANUAL_EN.md` (and `_PT.md`)
  - garbage-collector: `services/dt4mob-garbage-collector/README_USER.md`,
    `README_DEV.md` (and `_PT` variants)
- Build the DOCX manual: `docs/build-manual.sh <manual-dir>` (needs pandoc and
  pandoc-crossref).

## CI workflows

Present in `.github/workflows/`:

| Workflow | What it does |
|---|---|
| `build-chart.yml` | On push to `main` changing `charts/dt4mob/**`: packages the umbrella chart and pushes it to Harbor (OCI). |
| `build-certificate-service.yml` | Builds and pushes the certificate-service image to Harbor. |
| `build-controller.yml` | Builds and pushes the controller image to Harbor. |
| `lint-certificate-service.yml` | golangci-lint and `go test -race` for the certificate service. |
| `lint-controller.yml` | golangci-lint and `go test -race` for the controller. |

**Not covered by any workflow:** dt4mob-historical-api, dt4mob-historical-writer,
dt4mob-garbage-collector (no lint, test or image build in this repository), and
the sub-chart images, `dt4mob-site` and `images/keycloak-config`.

## License

The parent repository ATNoG/dt4mob contains a `LICENSE.txt` under the MIT
license. **This repository (dt4mob-platform) has no LICENSE file**, so no
license is stated here. Check with the maintainers before reusing this code.
