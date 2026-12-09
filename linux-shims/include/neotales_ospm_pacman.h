#ifndef NEOTALES_OSPM_PACMAN_H
#define NEOTALES_OSPM_PACMAN_H
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

uint32_t neotales_ospm_pacman_abi_version(void);
/* Callback string pointers are borrowed for the duration of the call.
 * Return 0 to continue, >0 to stop early, or <0 on callback error.
 * The library path must be trusted.
 * Return 0 on success or -1 on failure. */
int32_t neotales_ospm_pacman_list(
    const char *library, const char *root, const char *dbpath,
    int32_t (*callback)(void *context, const char *name, const char *version),
    void *context);

#ifdef __cplusplus
}
#endif
#endif
