#ifndef NEOTALES_OSPM_FLATPAK_H
#define NEOTALES_OSPM_FLATPAK_H
#include <stdint.h>

uint32_t neotales_ospm_flatpak_abi_version(void);
/* Callback string pointers are borrowed for the duration of the call.
 * Set user_scope != 0 to query per-user refs or 0 for system refs.
 * Return 0 to continue or nonzero to stop. Returns 0 on success or -1 on error. */
int32_t neotales_ospm_flatpak_list(
    const char *library, int32_t user_scope,
    int32_t (*callback)(void *context, const char *name, const char *version),
    void *context);
#endif
