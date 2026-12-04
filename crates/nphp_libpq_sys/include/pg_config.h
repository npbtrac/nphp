/*
 * nphp's pg_config.h for the libpq it vendors (configure makes this file
 * in a configured tree). It is what PostgreSQL 18.6's configure wrote on
 * x86_64 Linux with glibc for
 *
 *     configure --without-icu --without-readline --without-zlib \
 *         --without-zstd --without-lz4 --with-ssl=openssl --without-gssapi \
 *         --without-ldap --without-libcurl
 *
 * keeping only the defines libpq, src/common and src/port read, with the
 * differences of musl, aarch64 and macOS under #if. TLS (USE_OPENSSL) is
 * on the bundled OpenSSL 3.5 (nphp_openssl_sys's libssl and libcrypto),
 * which has every function configure checks for. Without GSSAPI and
 * OAuth's libcurl flow.
 *
 * nphp builds the portability functions of src/port that some C libraries
 * lack (strlcpy, strlcat, timingsafe_bcmp, getpeereid) on every system,
 * so HAVE_STRLCPY and friends stay undefined here.
 */

#define ALIGNOF_DOUBLE 8
#define ALIGNOF_INT 4
#define ALIGNOF_INT64_T 8
#define ALIGNOF_LONG 8
#define ALIGNOF_PG_INT128_TYPE 16
#define ALIGNOF_SHORT 2
#define BLCKSZ 8192
#define CONFIGURE_ARGS ""
#define DEF_PGPORT 5432
#define DEF_PGPORT_STR "5432"
#define HAVE_COMPUTED_GOTO 1
#define HAVE_DECL_STRLCAT 0
#define HAVE_DECL_STRLCPY 0
#define HAVE_DECL_STRNLEN 1
#define HAVE_DECL_STRSEP 1
#define HAVE_DECL_TIMINGSAFE_BCMP 0
#define HAVE_FSEEKO 1
#define HAVE_GCC__ATOMIC_INT32_CAS 1
#define HAVE_GCC__ATOMIC_INT64_CAS 1
#define HAVE_GCC__SYNC_CHAR_TAS 1
#define HAVE_GCC__SYNC_INT32_CAS 1
#define HAVE_GCC__SYNC_INT32_TAS 1
#define HAVE_GCC__SYNC_INT64_CAS 1
#define HAVE_GETIFADDRS 1
#define HAVE_GETOPT 1
#define HAVE_GETOPT_H 1
#define HAVE_GETOPT_LONG 1
#define HAVE_IFADDRS_H 1
#define HAVE_INET_ATON 1
#define HAVE_INET_PTON 1
#define HAVE_INTTYPES_H 1
#define HAVE_INT_OPTERR 1
#define HAVE_INT_TIMEZONE 1
#define HAVE_LIBCRYPTO 1
#define HAVE_LIBM 1
#define HAVE_LIBSSL 1
#define HAVE_MEMORY_H 1
#define HAVE_MKDTEMP 1
#define HAVE_PTHREAD 1
#define HAVE_PTHREAD_PRIO_INHERIT 1
#define HAVE_SOCKLEN_T 1
#define HAVE_SSL_CTX_SET_CERT_CB 1
#define HAVE_SSL_CTX_SET_CIPHERSUITES 1
#define HAVE_SSL_CTX_SET_KEYLOG_CALLBACK 1
#define HAVE_SSL_CTX_SET_NUM_TICKETS 1
#define HAVE_STDINT_H 1
#define HAVE_STDLIB_H 1
#define HAVE_STRERROR_R 1
#define HAVE_STRINGS_H 1
#define HAVE_STRING_H 1
#define HAVE_STRNLEN 1
#define HAVE_STRSEP 1
#define HAVE_STRSIGNAL 1
#define HAVE_STRUCT_OPTION 1
#define HAVE_STRUCT_TM_TM_ZONE 1
#define HAVE_SYSLOG 1
#define HAVE_SYS_STAT_H 1
#define HAVE_SYS_TYPES_H 1
#define HAVE_TERMIOS_H 1
#define HAVE_TYPEOF 1
#define HAVE_UNISTD_H 1
#define HAVE_USELOCALE 1
#define HAVE_VISIBILITY_ATTRIBUTE 1
#define HAVE_X509_GET_SIGNATURE_INFO 1
#define HAVE__BUILTIN_BSWAP16 1
#define HAVE__BUILTIN_BSWAP32 1
#define HAVE__BUILTIN_BSWAP64 1
#define HAVE__BUILTIN_CLZ 1
#define HAVE__BUILTIN_CONSTANT_P 1
#define HAVE__BUILTIN_CTZ 1
#define HAVE__BUILTIN_FRAME_ADDRESS 1
#define HAVE__BUILTIN_OP_OVERFLOW 1
#define HAVE__BUILTIN_POPCOUNT 1
#define HAVE__BUILTIN_TYPES_COMPATIBLE_P 1
#define HAVE__BUILTIN_UNREACHABLE 1
#define HAVE__STATIC_ASSERT 1
#define MAXIMUM_ALIGNOF 8
#define MEMSET_LOOP_LIMIT 1024
#define OPENSSL_API_COMPAT 0x10101000L
#define PACKAGE_BUGREPORT "pgsql-bugs@lists.postgresql.org"
#define PACKAGE_NAME "PostgreSQL"
#define PACKAGE_STRING "PostgreSQL 18.6"
#define PACKAGE_TARNAME "postgresql"
#define PACKAGE_URL "https://www.postgresql.org/"
#define PACKAGE_VERSION "18.6"
#define PG_INT128_TYPE __int128
#define PG_KRB_SRVNAM "postgres"
#define PG_MAJORVERSION "18"
#define PG_MAJORVERSION_NUM 18
#define PG_MINORVERSION_NUM 6
#define PG_VERSION "18.6"
#define PG_VERSION_NUM 180006
#define PG_VERSION_STR "PostgreSQL 18.6, 64-bit"
#define RELSEG_SIZE 131072
#define SIZEOF_LONG 8
#define SIZEOF_LONG_LONG 8
#define SIZEOF_OFF_T 8
#define SIZEOF_SIZE_T 8
#define SIZEOF_VOID_P 8
#define STDC_HEADERS 1
#define USE_OPENSSL 1
#define USE_SYSV_SHARED_MEMORY 1
#define USE_UNNAMED_POSIX_SEMAPHORES 1
#define XLOG_BLCKSZ 8192
#define pg_restrict __restrict

#if defined(__clang__)
#define PG_C_PRINTF_ATTRIBUTE printf
#define PG_CXX_PRINTF_ATTRIBUTE printf
#else
#define PG_C_PRINTF_ATTRIBUTE gnu_printf
#define PG_CXX_PRINTF_ATTRIBUTE gnu_printf
#endif

#if defined(__x86_64__)
#define HAVE__GET_CPUID 1
#define HAVE__GET_CPUID_COUNT 1
#endif

/* glibc's strerror_r() returns a char *; musl's and macOS's an int
 * (features.h defines __GLIBC__, which this header is read before). */
#if defined(__linux__)
#include <features.h>
#endif
#if !defined(__GLIBC__)
#define STRERROR_R_INT 1
#endif

#if defined(__APPLE__)
#define DLSUFFIX ".dylib"
#define HAVE_DECL_FDATASYNC 0
#define HAVE_DECL_F_FULLFSYNC 1
#define HAVE_DECL_MEMSET_S 1
#define HAVE_DECL_POSIX_FADVISE 0
#define HAVE_DECL_PREADV 1
#define HAVE_DECL_PWRITEV 1
#define HAVE_DECL_STRCHRNUL 0
#define HAVE_GETPEEREID 1
#define HAVE_STRUCT_SOCKADDR_SA_LEN 1
#define HAVE_XLOCALE_H 1
#else
#define DLSUFFIX ".so"
#define HAVE_DECL_FDATASYNC 1
#define HAVE_DECL_F_FULLFSYNC 0
#define HAVE_DECL_MEMSET_S 0
#define HAVE_DECL_POSIX_FADVISE 1
#define HAVE_DECL_PREADV 1
#define HAVE_DECL_PWRITEV 1
#define HAVE_DECL_STRCHRNUL 1
#define HAVE_EXPLICIT_BZERO 1
#define HAVE_POSIX_FADVISE 1
#define HAVE_POSIX_FALLOCATE 1
#define HAVE_PPOLL 1
#define HAVE_SYS_EPOLL_H 1
#define HAVE_SYS_PRCTL_H 1
#define HAVE_SYS_SIGNALFD_H 1
#endif
