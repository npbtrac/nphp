/*
 * nphp's pg_config_os.h: configure links src/include/port/<os>.h here;
 * nphp picks it by the compiler's own macros instead.
 */
#if defined(__APPLE__)
#include "port/darwin.h"
#else
#include "port/linux.h"
#endif
