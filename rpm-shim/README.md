# neotales-ospm-rpm-shim

LGPL-2.1-or-later C ABI shim for read-only native `librpm` database queries.

Isolates GPL/LGPL `librpm` linking behind a minimal C ABI boundary, mirroring
`neotales-ospm-pacman-shim` and `neotales-ospm-apt-shim`. MIT callers should
load the compiled shared library via `neotales-ospm-rpm`.
