#ifndef HAD_CONFIG_H
#define HAD_CONFIG_H
#ifndef _HAD_ZIPCONF_H
#include "zipconf.h"
#endif
/*
   config.h -- what libzip's CMake build writes for a Linux system
   (glibc or musl), without bzip2, xz, zstd and the AES crypto backends.

   Written by hand for nphp from config.h.in: only what both C libraries
   have is enabled (no arc4random(): zip_random_unix.c reads /dev/urandom;
   no fts.h, which only libzip's command-line tools use).
   SIZEOF_OFF_T and SIZEOF_SIZE_T come from build.rs, for the target.
 */
/* BEGIN DEFINES */
#define ENABLE_FDOPEN
#define HAVE_EXPLICIT_BZERO
#define HAVE_FILENO
#define HAVE_FCHMOD
#define HAVE_FSEEKO
#define HAVE_FTELLO
#define HAVE_LOCALTIME_R
#define HAVE_SNPRINTF
#define HAVE_STRCASECMP
#define HAVE_STRDUP
#define HAVE_STRTOLL
#define HAVE_STRTOULL
#define HAVE_STDBOOL_H
#define HAVE_STRINGS_H
#define HAVE_UNISTD_H
/* END DEFINES */
#define PACKAGE "libzip"
#define VERSION "1.12.1"

#endif /* HAD_CONFIG_H */
