# OSPM end-to-end suites

This test-only workspace member (`publish = false`) runs real backends against
disposable containers and CI host runners. It is never published, but it is a
normal workspace member so the committed root `Cargo.lock` pins its
dependencies (`testcontainers = "=0.29.2"` and `tempfile` are Unix-gated).

## Requirements

- Docker, with the daemon reachable through the default socket or `DOCKER_HOST`
  for container suites.
- A Unix host for container suites, because the injection wrappers are POSIX
  shell scripts.
- Rust 1.100.0, the repository toolchain.
- Container network egress to each image's package sources for setup and
  package installation. Container image tags in `apt`, `dnf`, and
  `language_tools` are pinned by multi-architecture `@sha256:` index digests.

No host package command is run. There is no `sudo`, no privileged container, no
bind mount and no published port.

## Opt-in variables

Both checks require the exact value `1`:

- `NEOTALES_OSPM_E2E=1` runs the Unix container suites (`apt`, `dnf`, and
  `language_tools`). Without it, each test prints a skip message and returns
  without touching Docker. With it and no reachable daemon, the test fails and
  says so instead of pretending to pass.
- `NEOTALES_OSPM_HOST_E2E=1` runs read-only host checks in `host_runners` on
  GitHub Actions `windows-latest` (`choco`, `winget`, and the `winget-native`
  COM connection probe) and `macos-latest` (mandatory preinstalled `brew`, plus
  opt-in `NEOTALES_OSPM_MACPORTS_E2E=1` for `port version` / MacPorts).

The Linux CI check lane runs the container suites after the generic workspace
test on non-PR builds; Windows/macOS lanes run `--test host_runners`. CI passes
`--locked` so a manifest change that was not locked fails the lane.

The dev-dependencies are gated to `cfg(unix)`. macOS still compiles the tests
(and skips them without the opt-in); Windows compiles an empty container test
binary because those files are `#![cfg(unix)]` while `host_runners` compiles on
all platforms.

## Running

From the repository root:

```sh
NEOTALES_OSPM_E2E=1 cargo test -p neotales-ospm-e2e --locked
NEOTALES_OSPM_HOST_E2E=1 cargo test -p neotales-ospm-e2e --test host_runners --locked
```

## Suites

### `tests/apt.rs` — Debian APT container lifecycle

Image pin:

```text
debian:12-slim@sha256:734a72b3d6142a71993b4bc580ca01d8ca687f77a2c422d96a961d3376b179bc
```

The multi-architecture index digest was resolved on 2026-11-21 with:

```sh
docker pull debian:12-slim
docker image inspect --format '{{index .RepoDigests 0}}' debian:12-slim
```

The tag text does not override the digest. One test drives the `Apt` type
through these operations, in order:

- `List`: `dpkg-query` reports `bash` with a version.
- `Pin` and `Unpin`: `apt-mark` holds and releases `bash`.
- `UpdateSources`: `apt-get update` refreshes container package lists.
- `Search`: `apt-cache` finds `hello`, its version and architecture.
- `Update`: `apt-get install --only-upgrade` runs for the installed `bash`.
- `Install`: `hello` is installed in the container.
- `Remove`: `hello` is removed and no longer appears in `List`.

`InstallFile` is not covered. The driver canonicalises the path on the host
process, so a container-local file has no host path to pass.

`Apt::with_executable` and `Apt::with_tools` are the documented injection
points. The test writes four wrappers (for `apt-get`, `apt-cache`, `dpkg-query`,
`apt-mark`) into a temporary directory that forward arguments to `docker exec`
in the container; the container id is quoted, the tool name is a constant, and
forwarded arguments remain positional and are never re-parsed. The wrappers
exist only while the test runs. Non-interactive apt behaviour is configured
inside the container through `/etc/apt/apt.conf.d/99-ospm-e2e` so the driver's
own argument construction is not altered. testcontainers removes the container
when `Container` is dropped, including on panic unwinding; `tempfile` removes
the wrapper directory.

### `tests/dnf.rs` — Fedora DNF container lifecycle

Uses `fedora:41` pinned by index digest to drive `Dnf` through `update_sources`, `search`, `list`,
`is_installed`, `install` (`ed`), and `remove` using a `dnf` wrapper around
`docker exec`. `Dnf::with_executable` plus `with_assume_yes(true)` is the
documented injection surface.

### `tests/language_tools.rs` — language-tool container lifecycle

Drives each language backend through its injected executable wrapper:

- `UvTool` on `ghcr.io/astral-sh/uv:python3.12-bookworm-slim` (`install`,
  `is_installed`, `list`, `update`, `remove`).
- `Gem` on `ruby:3.3-slim` (`search`, `install`, `is_installed`, `list`, `remove`).
- `Composer` on `composer:2` (`search`, `install`, `is_installed`, `list`,
  `update`, `remove`).
- `LuaRocks` on `alpine:3.21` (installs `lua5.4`/`luarocks5.4`, then `search`,
  `install`, `is_installed`, `list`, `remove`).
- `DotnetTool` on `mcr.microsoft.com/dotnet/sdk:9.0-alpine` (`search`, `install`,
  `is_installed`, `list`, `update`, `remove`).
- `Jbang` on `eclipse-temurin:21-jdk` (downloads the pinned `jbang` release
  ZIP, verifies its SHA-256 with `sha256sum -c` before extraction, then
  `install`, `is_installed`, `list`, `uninstall`).
- `MixEscript` on `elixir:1.18-otp-27-slim` (installs hex/rebar, then `install`,
  `is_installed`, `list`, `remove`).
- `Cabal` on `haskell:9.6-slim` (`update_sources`, `search`, `list`).
- `RvTool` on `ubuntu:24.04` (downloads the pinned `rv` release tarball,
  verifies its SHA-256 with `sha256sum -c` before extraction, installs Ruby 3.4,
  then `list`, `install`, `is_installed`, `remove`).

Setup shell commands run with `docker exec` inside the disposable container;
the backend itself only sees the wrapper executable.

### `tests/host_runners.rs` — read-only host CI runner checks

Gated behind `NEOTALES_OSPM_HOST_E2E=1`:

- On Windows: probes `WingetNative::connect()` (reporting the runtime class name
  or an unavailable COM server), requires `choco` and `winget` on the runner,
  and queries `choco list`/`search` and `winget list` without mutating the
  runner.
- On macOS: requires the preinstalled `brew` and queries `Brew::installed()`
  without mutating the runner. When `NEOTALES_OSPM_MACPORTS_E2E=1` is set or
  `port version` succeeds, requires `port version` and queries `port installed`
  (MacPorts) without mutating the runner.
- A platform-independent probe test keeps the target compiling everywhere.

### `tests/common/mod.rs`

Shared Unix helpers: `opt_in_enabled`, `start_sleep_container` (waits and drops
the container for cleanup), `exec_shell` for one-off container setup, and
`write_wrapper` for POSIX `docker exec` forwarding scripts.
