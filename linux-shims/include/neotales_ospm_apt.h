#ifndef NEOTALES_OSPM_APT_H
#define NEOTALES_OSPM_APT_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ABI version is incremented for incompatible changes. */
uint32_t neotales_ospm_apt_abi_version(void);

/* Return 1 if installed, 0 if not installed or unknown, -1 on error.
 * name must point to a NUL-terminated UTF-8 string for the duration of the call.
 * This shim serializes its own libapt-pkg calls with a shim-local mutex, which
 * does not coordinate with other libapt-pkg users in the process; callers must
 * still serialize all process-wide libapt-pkg access.
 */
int32_t neotales_ospm_apt_is_installed(const char *name);

#ifdef __cplusplus
}
#endif

#endif
