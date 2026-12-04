/* jconfigint.h for nphp's static build of libjpeg-turbo 3.2.1: what
 * src/jconfigint.h.in becomes with gcc or clang on Linux, without the SIMD
 * extensions. */

#define BUILD  "nphp"

#define HIDDEN  __attribute__((visibility("hidden")))

#undef inline

#define INLINE  __inline__ __attribute__((always_inline))

#define THREAD_LOCAL  __thread

#define PACKAGE_NAME  "libjpeg-turbo"

#define VERSION  "3.2.1"

#if defined(__SIZEOF_SIZE_T__)
#define SIZEOF_SIZE_T  __SIZEOF_SIZE_T__
#else
#define SIZEOF_SIZE_T  8
#endif

#if defined(__SIZEOF_LONG__) && defined(__SIZEOF_SIZE_T__) && __SIZEOF_LONG__ == __SIZEOF_SIZE_T__
#define HAVE_BUILTIN_CTZL
#endif

#if defined(__has_attribute)
#if __has_attribute(fallthrough)
#define FALLTHROUGH  __attribute__((fallthrough));
#else
#define FALLTHROUGH
#endif
#else
#define FALLTHROUGH
#endif

#ifndef BITS_IN_JSAMPLE
#define BITS_IN_JSAMPLE  8      /* use 8 or 12 */
#endif

#undef C_ARITH_CODING_SUPPORTED
#undef D_ARITH_CODING_SUPPORTED
#undef WITH_SIMD

#if BITS_IN_JSAMPLE == 8

#define C_ARITH_CODING_SUPPORTED 1

#define D_ARITH_CODING_SUPPORTED 1

#endif
