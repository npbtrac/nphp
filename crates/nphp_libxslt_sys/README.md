libxslt 1.1.45 (with libexslt 0.8.25), from
https://download.gnome.org/sources/libxslt/1.1/libxslt-1.1.45.tar.xz
(sha256 9acfe68419c4d06a45c550321b3212762d92f41465062ca4ea19e632ee5d216e, checked
against the published libxslt-1.1.45.sha256sum). Only the sources the build uses
(libxslt/ and libexslt/) and the licence (libxslt-1.1.45/Copyright) are kept;
config/ holds nphp's config.h and the xsltconfig.h and exsltconfig.h generated
from their `.h.in` files.

libxslt 1.1.45's configure script asks for libxml2 2.15.1 or later, but its
sources build and link against the libxml2 2.13.9 that `nphp_libxml2_sys`
vendors: every libxml2 function it calls is there. No gcrypt, so the EXSLT
crypto functions (`crypto:md5()` and friends) are not available, as in a PHP
built against a libxslt without gcrypt.
