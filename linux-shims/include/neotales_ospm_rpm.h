#ifndef NEOTALES_OSPM_RPM_H
#define NEOTALES_OSPM_RPM_H
#include <stdint.h>

uint32_t neotales_ospm_rpm_abi_version(void);
/* Callback string pointers are borrowed for the duration of the call.
 * Return 0 to continue or nonzero to stop. The librpm path must be trusted.
 * Return 0 on success or -1 on failure. */
int32_t neotales_ospm_rpm_list(
    const char *library,
    int32_t (*callback)(void *context, const char *name, const char *version),
    void *context);
#endif
