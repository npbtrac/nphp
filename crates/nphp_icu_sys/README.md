ICU4C 79.1, from
https://github.com/unicode-org/icu/releases/download/release-79.1/icu4c-79.1-sources.tgz
(sha512 9098adf9ba7fbe11d92963415cc80bf09de39ce1372414dbc2561e5f8ef57479a9fe4b6f7abc61911e4659e5953be987c459297d29e61b064d1931a16195a973,
checked against the release's SHASUM512.txt, whose signature SHASUM512.txt.asc
verifies with the "ICU Release Robot" key E52F07877A5805F9AF4AB0ACD46C5610D06E7001
from ICU's KEYS file). Kept: the licence (icu-79.1/LICENSE), the common and
i18n libraries (source/common, source/i18n: sources, headers and the
sources.txt lists build.rs reads), the stub data (source/stubdata) and the full,
untrimmed little-endian data file (source/data/in/icudt79l.dat), which
src/lib.rs embeds in the binary and hands to ICU with udata_setCommonData().

It is C++17: building it needs a C++ compiler for the target. CI's static musl
build runs in Alpine for that (its g++ and libstdc++ are built for musl).
