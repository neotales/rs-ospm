# neotales-ospm-linux-shims

Feature-gated LGPL-2.1-or-later C ABI shims for read-only native Linux package
database queries (`libapt-pkg`, `libalpm`, `librpm`, `libflatpak`).

Kept separate from `neotales-ospm-linux` so MIT downstream applications can load the
compiled `cdylib` dynamically without statically linking LGPL/GPL system libraries.
