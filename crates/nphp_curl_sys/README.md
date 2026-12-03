# nphp_curl_sys

libcurl 8.23.0 from <https://curl.se/download/curl-8.23.0.tar.gz> (SHA-256
`e3de77cfa6367083c776a26647fc9f633b538c06c3baa73d931a252ac8f72b49`, as
published on <https://curl.se/info>, and signed by Daniel Stenberg), with
TLS through the `rustls-ffi` crate 0.15.7 (the version curl 8.23.0's
`docs/RUSTLS.md` asks for) and the `ring` crypto provider.

`curl/` holds the release's `COPYING`, `include/curl/` and the `lib/`
sources and headers this build needs: the `.c` files that compile to
nothing with `config/curl_config.h` (FTP, SMTP, LDAP, SSH, QUIC, the other
TLS backends, ...) are left out. `config/curl_config.h` is written by hand
from what curl's `configure` finds on Linux; see its header for the
options. To update libcurl, replace `curl/` with the same files of a newer
release and check the configuration and the rustls-ffi version again.
