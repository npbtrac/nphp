/* Oniguruma's config.h for nphp, written by hand in place of the one
 * Oniguruma's configure script makes (src/config.h.in), so no autotools
 * run at build time. Every Unix C library nphp builds on (glibc, musl,
 * the BSDs and macOS) has these headers and alloca(); the sizes come from
 * the compiler. */

#ifndef NPHP_ONIGURUMA_CONFIG_H
#define NPHP_ONIGURUMA_CONFIG_H

#define HAVE_ALLOCA 1
#define HAVE_ALLOCA_H 1
#define HAVE_INTTYPES_H 1
#define HAVE_STDINT_H 1
#define HAVE_STDIO_H 1
#define HAVE_STDLIB_H 1
#define HAVE_STRINGS_H 1
#define HAVE_STRING_H 1
#define HAVE_SYS_STAT_H 1
#define HAVE_SYS_TIMES_H 1
#define HAVE_SYS_TIME_H 1
#define HAVE_SYS_TYPES_H 1
#define HAVE_UNISTD_H 1
#define STDC_HEADERS 1

#define SIZEOF_INT __SIZEOF_INT__
#define SIZEOF_LONG __SIZEOF_LONG__
#define SIZEOF_LONG_LONG __SIZEOF_LONG_LONG__
#define SIZEOF_VOIDP __SIZEOF_POINTER__

#define PACKAGE "onig"
#define PACKAGE_NAME "onig"
#define PACKAGE_TARNAME "onig"
#define PACKAGE_VERSION "6.9.10"
#define PACKAGE_STRING "onig 6.9.10"
#define PACKAGE_BUGREPORT ""
#define PACKAGE_URL ""
#define VERSION "6.9.10"

#endif /* NPHP_ONIGURUMA_CONFIG_H */
