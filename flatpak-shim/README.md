# neotales-ospm-flatpak-shim

LGPL-2.1-or-later C ABI shim for read-only native `libflatpak` queries.

Isolates LGPL `libflatpak` and GLib/GObject linking behind a minimal C ABI boundary,
mirroring `neotales-ospm-pacman-shim` and `neotales-ospm-rpm-shim`. MIT callers
should load the compiled shared library via `neotales-ospm-flatpak`.
