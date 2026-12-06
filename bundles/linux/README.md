# neotales-ospm-linux

Feature-gated MIT umbrella bundle for Linux package management backends.

Includes only MIT CLI backends and MIT dynamic shim clients (`apt`, `pacman`, `rpm`,
`flatpak`); LGPL C ABI shims (`*-shim`) remain standalone crates to avoid static LGPL/GPL
linkage into downstream MIT binaries.
