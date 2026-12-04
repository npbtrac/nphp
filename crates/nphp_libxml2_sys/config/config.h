/* libxml2's config.h for nphp: a static library with no network, zlib,
 * lzma, ICU, modules or catalogs. Written from config.h.cmake.in for
 * Linux (glibc and musl) and macOS. */
#define ATTRIBUTE_DESTRUCTOR __attribute__((destructor))
#define HAVE_ATTRIBUTE_DESTRUCTOR 1
#define HAVE_FCNTL_H 1
#define HAVE_GETTIMEOFDAY 1
#define HAVE_PTHREAD_H 1
#define HAVE_STAT 1
#define HAVE_STDINT_H 1
#define HAVE_SYS_STAT_H 1
#define HAVE_SYS_TIME_H 1
#define HAVE_UNISTD_H 1
#define VERSION "2.13.9"
#define XML_THREAD_LOCAL _Thread_local
