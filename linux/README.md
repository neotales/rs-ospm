# neotales-ospm-linux

Feature-gated MIT Linux package manager CLI backends (`apt-cli`, `pacman-cli`,
`dnf-cli`, `yum-cli`, `flatpak-cli`, `aur`) and MIT dynamic clients for LGPL native
shims (`apt-native`, `pacman-native`, `rpm-native`, `flatpak-native`).

All backends default to disabled (`default = []`) so callers only link what they enable.
LGPL shims live separately in `neotales-ospm-linux-shims`.
