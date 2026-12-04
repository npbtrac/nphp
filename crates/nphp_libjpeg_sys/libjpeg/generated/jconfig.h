/* jconfig.h for nphp's static build of libjpeg-turbo 3.2.1: what
 * src/jconfig.h.in becomes with CMake's defaults on Linux (libjpeg v6b
 * API/ABI, arithmetic coding on), but without the SIMD extensions. */

#define JPEG_LIB_VERSION  62

#define LIBJPEG_TURBO_VERSION  3.2.1

#define LIBJPEG_TURBO_VERSION_NUMBER  3002001

#define C_ARITH_CODING_SUPPORTED 1

#define D_ARITH_CODING_SUPPORTED 1

#define MEM_SRCDST_SUPPORTED  1

/* WITH_SIMD is not defined: nphp builds the C code paths only. */

#ifndef BITS_IN_JSAMPLE
#define BITS_IN_JSAMPLE  8
#endif

/* RIGHT_SHIFT_IS_UNSIGNED is not defined (gcc and clang shift signed
 * values arithmetically). */
