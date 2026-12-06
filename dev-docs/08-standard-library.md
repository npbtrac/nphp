# The standard library

Roadmap step 3 ([issue #5](https://github.com/npbtrac/nphp/issues/5)): enough
of PHP's built-in functions and classes for Composer and PHPUnit to run,
and an `nphp` command that works wherever a tool expects `php`.

## What to write first: the census

PHP has thousands of built-in functions and classes, and the applications
use a fraction of them. `tools/census_builtin.php` counts the ones they
use, so they are written in that order:

```sh
php8.5 tools/census_builtin.php --nphp target/debug/nphp
```

It reads the corpus (see [00-overview.md](00-overview.md#real-world-corpus)):
WordPress, Laravel's `vendor/` without PHPUnit, PHPUnit, and Composer (the
`composer` phar on `PATH`). It tokenizes every file with PHP's own lexer,
resolves names as PHP does (`use` imports, namespaces, and the global
fallback that functions have and classes don't), and counts each built-in
function that is called and each built-in class that is created, extended,
implemented, caught, checked with `instanceof` or named in a type.

The report, [builtin_census.txt](builtin_census.txt), has one section per
project. Each lists what that project uses and the projects before it
don't, most used first, with the extension each name belongs to. With
`--nphp`, every name is also checked with `function_exists()` and
`class_exists()` under nphp and marked `done` or `missing`.

Run it again after adding functions, and commit the new report with them.

## How an extension is built

Every extension registers through one crate, `nphp_ext_api`, the same way
an extension from another repository would. Each is its own crate
(`nphp_ext_standard`, ...) and a Cargo feature of `nphp_cli`
(`ext-standard`, ...), on by default, so a build can leave it out.

An extension is an `ExtensionModule`:

- **a stub**: PHP declarations of its constants, functions and classes.
  Stubs are generated from PHP 8.5's own reflection, so every parameter
  name, type and default value is PHP's:

  ```sh
  php8.5 tools/generate_extension_stub.php standard > crates/nphp_ext_standard/src/standard.stub.php
  ```

  Core and SPL have scripts of their own (`tools/generate_core_stub.sh`,
  `tools/generate_spl_stub.sh`) that leave out the classes the engine
  declares itself, and, for SPL, the classes nphp doesn't have yet.
  `--skip-constant` leaves out a constant whose value depends on the
  build (iconv's `ICONV_IMPL` and `ICONV_VERSION`); the extension adds it
  itself (`ExtensionModule::constant_items`):

  ```sh
  php8.5 tools/generate_extension_stub.php --skip-constant ICONV_IMPL --skip-constant ICONV_VERSION iconv > crates/nphp_ext_iconv/src/iconv.stub.php
  ```

  A method's tentative return type (PHP 8.1+) is written with
  `/** @tentative-return-type */` before it, as in php-src's stubs. The
  engine's own interfaces (`Iterator`, `ArrayAccess`, `Countable`, ...)
  are in `crates/nphp_vm/src/engine.stub.php`, written by
  `tools/generate_engine_stub.sh` (`--only-class`), and load before any
  extension.
  `--constant-value Class::NAME value` gives a class constant the value of
  nphp's build instead, and `--skip-property Class::name` leaves out a
  property the class's own handlers compute (php-src's `read_property`),
  which the extension's payload answers:

  ```sh
  php8.5 tools/generate_extension_stub.php --skip-property ZipArchive::lastId --skip-property ZipArchive::status --skip-property ZipArchive::statusSys --skip-property ZipArchive::numFiles --skip-property ZipArchive::filename --skip-property ZipArchive::comment --constant-value ZipArchive::LIBZIP_VERSION 1.12.1 zip > crates/nphp_ext_zip/src/zip.stub.php
  ```

- **handlers**: a Rust function for each function and method it
  implements, listed by name.

The engine compiles the stub once per process and runs its top level (the
`const` statements). Each function or method with a handler gets a
`CallNative` instruction in place of its empty body, after the code that
fills in default values. So a built-in function is called like a PHP
function: a frame is made, the arguments are bound to the parameters and
checked against their types. Named arguments, defaults, by-reference
parameters and variadics need nothing special, and the handler reads
arguments that already have the declared type.

What differs for a built-in function (`CompiledFunction::is_internal`) is
done by the engine, as PHP does:

- too few or too many arguments throw `ArgumentCountError`: "str_repeat()
  expects exactly 2 arguments, 3 given";
- a `TypeError` has no "called in ... on line ..." suffix;
- in weak mode, null passed to a non-nullable scalar parameter is
  deprecated ("Passing null to parameter #1 ($string) of type string is
  deprecated") and becomes `""`, `0`, `0.0` or `false`;
- warnings and exceptions point at the line that called the function, and
  a callback it calls shows as `[internal function]` in stack traces.

A function without a handler isn't declared, so `function_exists()`
reports what nphp can actually run. A method without a handler stops the
script with "not supported yet".

A handler gets a `NativeContext`: its arguments, output, warnings
(`report_warning()` adds the "func(): " prefix), calling PHP callables,
`__toString()`, creating objects, constants, INI settings and per-request
state. An INI setting can have a check (`IniEntry::check_value`, php-src's
`on_modify` handler): a value it rejects keeps the old one, with a "PHP
Startup" warning for `-d` and a warning and false for `ini_set()`
(`date.timezone`), or no warning when the check's error text is empty
(`mbstring.language`). `IniEntry::setting_deprecation` is a
deprecation ("Use of mbstring.internal_encoding is deprecated") and when
php-src's handler reports it: whenever the setting is set, before the
check (`DeprecationTiming::BeforeCheck`, mbstring's settings), or only
with `ini_set()`, once the check accepts the value
(`DeprecationTiming::RuntimeAfterCheck`, iconv's). An error is a `NativeError`: an exception to throw, or an error
from PHP code the handler called, which the engine carries on with.
`call_method()` calls a declared method whatever its visibility, as
php-src's `zend_call_method()` does (`SplHeap` calls a protected
`compare()`), and `coerce_int_argument()` reads an untyped parameter the
way `zend_parse_parameters()` reads `l`. `replace_error_handling()` is
php-src's `EH_THROW`: while it is on, a warning becomes an exception
(`RegexIterator` with a bad pattern), and `is_catchable_error()` tells an
exception from `exit()` or a fatal error (`CATCH_GET_CHILD`).

### File access

Every read or write of the file tree goes through one interface,
`FileAccess` (`crates/nphp_ext_api/src/file_access.rs`), never `std::fs`:
`include` and `require`, and every file function (`file_exists()`,
`stat()`, `file_get_contents()`, `file_put_contents()`, `scandir()`,
`glob()`, `unlink()`, `mkdir()`, `hash_file()`, `getimagesize()`, ...).
An extension gets it from `NativeContext::get_file_access()`. Its methods
follow the system calls (`read_file_metadata()` is `stat(2)`,
`canonicalize_path()` is `realpath(3)`, ...) and return `io::Error`s with
the system's errno, so the warnings stay PHP's. `fopen()` of a path gets
an `OpenFile` from `open_file()` (`read(2)`, `write(2)`, `lseek(2)`,
`ftruncate(2)`, `fstat(2)`, `flock(2)`), and `opendir()` reads
`read_directory_listing()`.

### Streams

`nphp_ext_api::php_stream` is php-src's `main/streams`: a `PhpStream` is
what a "stream" resource holds. It keeps php-src's generic state (the
position the script sees, the end-of-file flag, the 8 KB read buffer of
a file stream, so `feof()` turns true when PHP's does) over a backend:
a file (`OpenFile`), memory (`php://memory`, `php://temp`, `data:`), the
process's standard input, output and error, the script's output
(`php://output`, through the output buffers), the request body
(`php://input`, empty on the command line) or a directory listing.
`STDOUT` and `php://stdout` write to the engine's output past the output
buffers, so they keep their order with `echo`. A stream collects its
warnings and reports them once it is no longer borrowed, since an error
handler may use the same stream. The `standard` functions on streams are
in `stream_function.rs` (`fopen()` and the `f*()` functions, the
`stream_*()` functions, stream contexts, `opendir()` and `dir()`); the
whole-file functions (`file_get_contents()`, `file()`, `copy()`, ...)
open a stream for a URL and keep reading plain paths through
`FileAccess`. `fgetcsv()` reads further lines while a field is still
enclosed (php-src's `php_fgetcsv()`, which `str_getcsv()` shares).
A user stream wrapper (`stream_wrapper_register()`,
`php_stream/user_wrapper.rs`, ported from php-src's `userspace.c`) is a
PHP class whose methods do the wrapper's operations: the streams call
`stream_open()`, `stream_read()` and the others, and `file_exists()`, the
`stat()` family, `unlink()`, `rename()`, `mkdir()`, `rmdir()`, `touch()`,
`chmod()`, `chown()`, `opendir()`, `scandir()` and `include` call
`url_stat()`, `unlink()`, `dir_opendir()`, ... A class can take over
`file://`, and then gets the plain paths too. An operation takes the
stream's state out while a method runs, so a method that uses the same
stream finds it busy (php-src refuses `fclose()` there too); an
exception a method throws stays pending until the built-in function
returns. A stream freed without `fclose()` still runs `stream_close()`,
which the engine calls with the pending destructors.

Stream filters (`php_stream/stream_filter.rs`, ported from php-src's
`filter.c`, `filters.c` and `user_filters.c` as PHP 8.5.13 has them) sit
on a stream's read chain or write chain: reads fill the read buffer
through the read chain, chunk by chunk, and writes go through the write
chain before the backend, which `fflush()`, a seek and closing flush.
Data moves as brigades of buckets, and each filter says whether it passes
data on, needs more (`PSFS_FEED_ME`) or broke the stream. The built-in
filters are `string.rot13`, `string.toupper`, `string.tolower`,
`convert.base64-*` and `convert.quoted-printable-*` (with their
`line-length`, `line-break-chars`, `binary` and `force-encode-first`
options, and php-src's output buffer sizes, which decide where its
quoted-printable encoder looks ahead), `consumed` and `dechunk`. A user
filter is a `php_user_filter` subclass (`stream_filter_register()`, with
`name.*` wildcards); its `filter()` gets the brigades as resources and
moves `StreamBucket` objects with the `stream_bucket_*()` functions
(`filter_function.rs` in `nphp_ext_standard`). `php://filter/read=a|b/
write=c/resource=...` opens a stream with filters, `include` included.
A stream with filters freed without `fclose()`, and one still open when
the script ends, flushes its filters too: the engine finishes it with the
pending destructors (`take_dropped_stream_items()`,
`close_filtered_streams()`). Not yet: `php://fd/`.

Sockets (`socket_function.rs`, php-src's `fsock.c` and `streamsfuncs.c`,
over `php_stream/socket_transport.rs`, php-src's `transports.c` and
`xp_socket.c`): `fsockopen()`, `pfsockopen()`, `stream_socket_client()`,
`stream_socket_server()`, `stream_socket_accept()`,
`stream_socket_get_name()`, `stream_socket_shutdown()`,
`stream_socket_enable_crypto()` and `stream_get_transports()` for the
`tcp`, `udp`, `unix` and `udg` transports and the ones an extension
registers (`ExtensionModule::socket_transport_items`, php-src's
`php_stream_xport_register()`: openssl's `ssl`, `tls`, `tlsv1.0` ...
`tlsv1.3`, and its `tcp`, which takes over the core's as php-src's does).
A socket is a stream over its descriptor, like a `proc_open()` pipe
(`create_socket_stream()`), with the transport's stream type
(`tcp_socket/ssl`, ...) and the name it was opened by as its `uri`, so the
stream functions and `stream_select()` work on it; a failure warns
"Unable to connect to host:port (Connection refused)" and sets
`$error_code` and `$error_message`, a failed host lookup warns php-src's
"php_network_getaddresses: getaddrinfo for ... failed" first. A socket of
a registered transport holds its crypto layer (`php_stream/socket_crypto.rs`,
`SocketCryptoLayer`: php-src's `PHP_STREAM_OPTION_CRYPTO_API`), which
reads and writes the socket while crypto is on; `feof()` asks the peer
without waiting (`PHP_STREAM_OPTION_CHECK_LIVENESS`), and a read counts
the progress of a context's `notification` callable. The stat functions
(`is_file()`, `stat()`, ...) read a `file://` URL as its local path. Not
yet: `stream_socket_pair()`, `stream_socket_recvfrom()`/`sendto()`,
`STREAM_CLIENT_ASYNC_CONNECT`, persistent sockets and `open_basedir`.

DNS (`dns_function.rs` and `dns_record.rs`, php-src's `dns.c` of PHP
8.5.13): `dns_get_record()` with every type PHP knows (A, NS, CNAME, SOA,
PTR, HINFO, CAA, MX, TXT, AAAA, SRV, NAPTR and A6, `DNS_ANY` and
`DNS_ALL`), the `$authoritative_name_servers` and `$additional_records`
arrays and `$raw`, `dns_check_record()`/`checkdnsrr()` and
`dns_get_mx()`/`getmxrr()`. The query goes to the system resolver as
php-src's does on Linux: `res_nsearch()` on a fresh resolver state with
glibc (linked with libresolv), `res_search()` with musl, through a small
C shim (`c/nphp_dns_shim.c`, built by the crate's `build.rs`) because
`struct __res_state` is the C library's. The answer is parsed in Rust:
`php_parserr()` and `dns_get_mx()`'s loop step by step, with glibc's
`dn_expand()` and `dn_skipname()` (name compression, loop detection, the
255-byte limit, `ns_name_ntop()`'s `\.` and `\DDD` escapes) over offsets
into the 64 KiB answer buffer, so a truncated or hostile answer never
reads outside it. It keeps PHP 8.5.13's quirks: a record whose data runs
short is published as far as it was read and ends the section, an A
record reads four bytes and an AAAA record sixteen whatever their length,
the A6 partial byte is printed where later digits overwrite it,
`dns_get_mx()` steps over an exchange by its name's length, and the
type-by-type queries, the `DNS_T_ANY` query for the additional records
and the warnings ("A temporary server error occurred.", "An unexpected
server failure occurred.", "DNS Query failed", "Unable to parse DNS data
received") are php-src's. musl's resolver has no search list and gives
a SERVFAIL (after its retries) as an empty answer instead of `TRY_AGAIN`,
so the static musl build can differ from glibc's there. Checked locally
against PHP 8.5.13 with a fake DNS server in a network namespace serving
every record type and hostile answers (compression loops, pointers past
the end, short and oversized records, huge counts): the same output byte
for byte. The network databases go through
the C library too: `getprotobyname()`, `getprotobynumber()`,
`getservbyname()` and `getservbyport()` (one lookup at a time, as their
entries are static), and the host functions refuse NUL bytes as php-src's
path parameters do.

URL wrappers (`http_wrapper.rs` and `ftp_wrapper.rs` in the standard
extension, ported from php-src's `http_fopen_wrapper.c` and
`ftp_fopen_wrapper.c`): `http://` and `ftp://`, which the standard
extension registers, and `https://` and `ftps://`, which openssl registers
(the same wrappers, as in php-src). They are URL wrappers
(`NativeWrapperEntry::is_url`): `allow_url_fopen=0` refuses them, and so
does `include` unless `allow_url_include`, with php-src's "http:// wrapper
is disabled in the server configuration by allow_url_include=0". A
wrapper can make the whole stream itself (`NativeWrapperEntry::make_stream`):
the `http://` stream is the request's socket, positioned at the body, with
the `http` wrapper type, the response headers as its `wrapper_data` and
the `dechunk` filter for a chunked body; it sends the `http` context
options (`method`, `header`, `content`, `user_agent` or the `user_agent`
setting, `from`, `protocol_version`, `request_fulluri`, `proxy` with
`CONNECT` for `https://`), follows redirects (`follow_location`,
`max_redirects`, relative locations, 307/308 keeping the method, the
credentials dropped for another origin), reads `1xx` and folded headers,
and fails with php-src's messages ("HTTP request failed! HTTP/1.1 404 Not
Found", the URL's password hidden as `...@`) unless `ignore_errors`. The
headers go to the caller's `$http_response_header` and to
`http_get_last_response_headers()`; PHP 8.5's compiler deprecates reading
`$http_response_header`, and so does nphp's
(`check_response_header_read()`), except as the argument of a call: php-src
flags those only when it knows the function at compile time, which nphp's
compiler doesn't. The `ftp://` stream is the data
connection (`EPSV`, else `PASV`) of `RETR`, `STOR` or `APPE` (with the
`overwrite` and `resume_pos` options), whose control connection reads the
transfer's result and sends `QUIT` when the stream closes
(`PhpStream::set_close_hook()`, php-src's `stream_closer`); its path
operations do `stat()` (`CWD`, `SIZE`, `MDTM`), `opendir()` (`NLST`),
`unlink()`, `rename()`, `mkdir()` (recursive too) and `rmdir()`.
`ftps://` is explicit FTPS (`AUTH TLS`, `PBSZ 0`, `PROT P`). The context's
`notification` callable gets the connect, MIME type, file size, redirect,
authentication, failure and progress notifications. The `ftp`
extension's `ftp_*()` functions are in `nphp_ext_ftp`. Not yet: the
`uri_parser_class` context option (URLs are read with `parse_url()`'s parser).

Other programs run as in php-src's `exec.c`, `proc_open.c` and `file.c`
(`process_function.rs`): a command string runs through `posix_spawn(3)`
of `/bin/sh -c` (with glibc's `--` for `popen()`, `exec()`, `system()`,
`passthru()` and `shell_exec()`, which the backtick operator calls, with
PHP 8.5's deprecation), a `proc_open()` array runs the program itself
(`posix_spawnp()`). `proc_open()` takes every descriptor spec (`pipe`,
`socket`, `file`, `redirect`, `null`, `pty`, or a stream, whose
descriptor the child gets a copy of), `$cwd` and `$env_vars`; its
`$options` only matter on Windows, as in PHP. The parent's ends are
streams over the descriptor (`php_stream/pipe_stream.rs`, php-src's
"STDIO" streams of `plain_wrapper.c`): one `read(2)` per read, nothing
read ahead of a non-blocking pipe, no seeking. A `popen()` stream owns
its child: closing it waits for the child, and `pclose()` gives the exit
status. The "process" resource keeps its pipes open until `proc_close()`
(which waits) or until it is freed (which doesn't), and remembers the
exit status `proc_get_status()` saw (PHP 8.3's `cached`). A stream gives
its descriptor through `PhpStream::cast_to_descriptor()` (php-src's
`php_stream_cast()`, with its warnings and a user stream's
`stream_cast()`), which `stream_select()` uses too; `stream_select()`
waits with `ppoll(2)`, counting ready streams as Linux's `select(2)`
does, and a stream with read-ahead bytes is readable at once. Before a
child starts, the engine's standard output is flushed, so output keeps
its order with a child writing to the same descriptor. Not yet:
`disable_functions` (nphp has no such setting), and running nphp itself
as a child the way PHP tests use `PHP_BINARY` (the `php`-compatible
command line is a roadmap item of its own).

An extension adds its own wrappers and filters, as php-src's do in their
`MINIT`: its `ExtensionModule` lists `stream_wrapper_items`
(`NativeWrapperEntry`: a protocol and the function that opens it) and
`stream_filter_items` (`NativeFilterEntry`: a name or `name.*` pattern and
the function that makes a `NativeFilter`), which the engine registers when
it loads the extension. `stream_get_wrappers()` and `stream_get_filters()`
list them before the built-in ones, as PHP does for zlib and iconv. A
wrapper's stream is a `NativeStreamBackend` (php-src's `php_stream_ops`:
read, write, seek, flush, close, locking, and `stat` for `fstat()`; a
backend without `ops->seek` says so with `can_seek_native()`, and only
moves forward by reading); one still open when the script
ends is closed then, so it flushes. An extension's function can return a
stream of its own (`register_native_stream()`, or
`register_named_native_stream()` with the `uri` php-src's extension sets:
`ZipArchive::getStream()` gives the entry's name), and
`defer_native_close()` hands the engine a backend to close with a context,
for data freed while its closing still runs PHP code or warns.
zlib's `gzdopen()` gets the inner stream's descriptor through
`PhpStream::cast_to_descriptor()` (below). A wrapper can also have path operations (`NativePathOperations`: php-src's `url_stat`, `dir_opener`, `unlink`, `rename`, `stream_mkdir` and `stream_rmdir`), which the file functions, `opendir()`, `scandir()` and SPL's file classes use (`stat_wrapper_path()`, `read_wrapper_directory()`); its open and directory errors are logged with `log_wrapper_error()` and shown in the "Failed to open stream" warning, as php-src's wrapper error list, and its stream can carry the path `include` names the file by (`opened_path`). zlib adds `compress.zlib://`
and `zlib.*`; iconv adds `convert.iconv.*`; zip adds `zip://`.

The one implementation today is the disk (`DiskFileAccess`); the compiled
bundles of issue #20 will add one that reads a site's files from a list
of bundle files, and no file function has to change. `nphp_vm`'s
`run_script_with_file_access()` runs a script on another implementation:
`crates/nphp_cli/tests/file_access_test.rs` runs the file functions and
`include` against an in-memory tree and checks the output is the same as
on a real directory. Still outside it: the CLI reading the main script,
`/proc` reads (memory usage, the stack limit), and the current directory
(`getcwd()`/`chdir()`), which a bundle may need to move into it.

### Internal classes with their own object handlers

php-src gives some classes object handlers of their own. The engine asks
an object's Rust data (`ObjectPayload`) for each, and falls back to
PHP's standard behavior when it gives none:

| php-src handler | `ObjectPayload` method | Used by |
|---|---|---|
| `get_properties` (what `var_dump()`, `print_r()`, `var_export()`, `(array)` and `json_encode()` show) | `collect_shown_element_items()` | `SplFixedArray` shows its elements as `[0] => ...`; `ArrayObject` shows its storage |
| `get_iterator` (a separate cursor per `foreach`, `yield from`, `iterator_to_array()`, ...) | `create_iteration_payload()`; the engine wraps the cursor in an `InternalIterator` | `SplDoublyLinkedList`, the heaps, `SplFixedArray`, `ArrayIterator` |
| `read_dimension`/`write_dimension` with a pointer | `update_element()` | `ArrayObject`: `$ao['a']['b'] = 1` and `$ao[] = 1` change the storage in place; `SplFixedArray`'s `[] operator not supported` error |
| `has_dimension` (`isset`, `empty`, `??`) | `read_element()` | `ArrayObject`: `isset()` is false for a null value |
| `get_properties` itself | `has_properties_handler()` | `SplFixedArray` can't back an `ArrayObject` |
| `unset_dimension` | `remove_element()` | `SplObjectStorage`: `unset($s[$o])` doesn't rewind |
| `compare` (`==`) | `collect_compared_entries()` | `SplObjectStorage` compares its contents |
| `get_method` (calls to methods the class doesn't have) | `find_forwarded_object()` | `IteratorIterator` and `RecursiveIteratorIterator` pass them to the inner iterator |
| `clone_obj` set to `NULL` | `is_uncloneable()` | the iterators that can't be cloned |
| `cast_object` giving the object's id for `(int)` | `is_int_cast_to_id()` | `CurlHandle` and `CurlMultiHandle`: `(int) $handle` is the object's id, as it was the resource id |
| `get_properties_for` (entries added to a copy of the properties) | `collect_added_property_items()` | `DateTime` shows `date`, `timezone_type` and `timezone`; `DatePeriod` its `start`, `interval`, ... |
| `compare` across classes that share the handler (`<`, `==`, ...) | `compare_payload()` | `DateTime` with `DateTimeImmutable` by their time; `DateInterval` warns "Cannot compare DateInterval objects" |
| `read_property`/`has_property` for properties kept out of the table | `read_missing_property()` | `DatePeriod`'s properties, made at each read; a `DateInterval` made from a string |
| `cast_object` for `_IS_BOOL`, `IS_LONG`, `IS_DOUBLE`, `_IS_NUMBER` (and `IS_STRING` where no `__toString()` can run) | `cast_payload_scalar()` | SimpleXML: an element is its text in `(int)`, `(float)`, arithmetic and comparison with a scalar, and an empty element is false in `if` and `(bool)` |
| `write_property`, `get_property_ptr_ptr`, `unset_property` that throw | `describe_property_write_error()`, with `get_write_error_class()` for the exception's class | `DatePeriod`'s "Cannot modify readonly property DatePeriod::$start"; Reflection's "Cannot set read-only property ReflectionMethod::$name" (a `ReflectionException`) |

An internal class that computes its properties with the engine's help
(it may make objects, warn or throw) gives a `NativePropertyHandler`
(`ObjectPayload::get_property_handler()`); each hook answers `None` to
leave the access to the usual handling:

| php-src handler | `NativePropertyHandler` field | Used by |
|---|---|---|
| `read_property`, `write_property`, `has_property`, `unset_property`, `get_debug_info` | `read_property`, `write_property`, `has_property` (`isset()`; `empty($o->p)` asks it with `PropertyCheckKind::NotEmpty`), `unset_property`, `collect_debug_items` | DOM's properties, mysqli's, `PDORow`'s; SimpleXML's elements |
| `read_property` with `BP_VAR_IS` (`isset($o->p->q)`, `$o->p ?? $d`) | `read_quiet_property` | SimpleXML: a missing element is null there, an empty list elsewhere |
| `get_property_ptr_ptr` (the property a write goes into: `$o->p->q = $v`, `$o->p[] = $v`, `$o->p .= $v`, `unset($o->p[0])`) | `fetch_property_pointer`: a temporary the write works on, or `None` (php-src's NULL) to work on what `read_property` gives | SimpleXML creates the missing element here |
| `read_dimension` (and `isset($o[$k])` without `has_dimension`) | `read_dimension` | DOM's node lists, `PDORow`, SimpleXML |
| `read_dimension` with `BP_VAR_W` (`$o[$k]->p = $v`, `$o[]->p = $v`) | `fetch_write_dimension` (the key is `None` for `[]`; `Instruction::FetchAppendDimension`) | SimpleXML appends the missing element |
| `write_dimension`, `has_dimension`, `unset_dimension` on a class that isn't an `ArrayAccess` | `write_dimension` (`$o[$k] = $v`, `$o[] = $v`), `has_dimension` (`isset()`, `empty()`), `unset_dimension` | SimpleXML's attributes and n-th elements |
| `get_properties` (`var_export()`, `(array)`, `json_encode()`, `get_object_vars()`, `settype()`, `http_build_query()`) | `collect_property_items` (`NativeContext::read_shown_properties()` for extensions) | SimpleXML's `sxe_get_prop_hash()` |

The engine uses a dimension hook only while the class keeps the built-in
`offsetGet()`, `offsetSet()` or `offsetUnset()`, and the iteration hook
only while it keeps the built-in `getIterator()`, as php-src does when a
subclass overrides them. `InternalIterator` itself is Core's: an
extension makes one with `create_internal_iterator()` and an
`IterationCursor`.

### Declared code, as data

php-src's Reflection reads `zend_class_entry` and `zend_function`
directly. An nphp extension asks the engine instead, through
`EngineInspector` (`NativeContext::get_engine_inspector()`), which
returns plain descriptions (`crates/nphp_ext_api/src/engine_description.rs`):

- `describe_class()`: a `ClassDescription`, with its kind, modifiers,
  parent, interfaces and traits, file, lines and doc comment, the
  extension of a built-in class, and its methods, properties and
  constants by name in php-src's order (the class's own, then its traits',
  then the inherited ones);
- `describe_function()`: a `FunctionDescription` of a function, a method
  (`FunctionTarget::ClassMethod`) or a closure, with its
  `ParameterDescription`s and return type; `describe_closure()` adds what
  a closure is bound to and its `use` variables;
- `describe_property()` and `describe_constant()`;
- attributes as `AttributeDescription`s (on classes, functions,
  methods, closures, parameters, properties and constants): the name,
  the argument names, the target and whether it is repeated, with an
  `AttributeSource` the engine uses to compute the arguments
  (`evaluate_attribute_arguments()`, in the declaration's class scope);
- types as `TypeDescription`s: the text PHP writes and the parts
  (`TypePart`) in php-src's order for `ReflectionUnionType::getTypes()`,
  with `self` and `parent` resolved where php-src resolves them;
- property hooks as functions (`FunctionTarget::PropertyHook`), and a
  class's trait aliases (`use T { m as alias; }`);
- running code: `describe_generator()` (its function, which is kept
  once it has finished, its file and line, `$this` and the generator it
  runs through `yield from`) and `describe_fiber()` (its status, where it
  runs or suspended, its callable), with `read_generator_trace()` and
  `read_fiber_trace()` building `debug_backtrace()`-style arrays from the
  frames: a suspended frame is read where its generator or fiber keeps
  it, a running one where it sits on the VM's stack;
- `describe_global_constant()` (its declared name, value, file, extension
  and attributes; the VM remembers where each constant came from) and
  `describe_extension()` (its version, functions, classes, constants in
  the order they were declared, and INI settings).

And the actions Reflection needs: `evaluate_parameter_default()`,
`read_constant_value()` whatever the visibility, `read_scoped_property()`
and `write_scoped_property()` (as code of a class would, so type checks,
readonly and hooks apply; or, for `getRawValue()` and `setRawValue()`,
as the property's own hook would, past the hooks), the static property and default property
readers, `call_function_target()` (whatever the visibility, with named
arguments), `call_from_attribute()` (a call made as if from where an
attribute is written: its file, line and `strict_types`, as php-src calls
an attribute's constructor) and `make_target_closure()`.

The compiler keeps what these need: each function's end line and doc
comment, each class's end line and doc comment, each property's doc
comment and whether a constructor parameter declared it, and, for each
parameter with a default, a small initializer function that computes the
default on its own (calls still fill defaults with the function's opening
code) and the constant the default names (`PHP_EOL`, `self::LIMIT`).
Each declaration also keeps its attributes (`AttributeInfo`): the
resolved name, the argument names, the line, and a small function that
computes the arguments, compiled with php-src's checks (no unpacking, no
positional argument after a named one, no duplicate names, constant
expressions with `new`, and PHP's own attributes only where they may go
and not repeated). The unit format is at version 4.

PHP's own attribute classes (`Attribute`, `Deprecated`, `Override`,
`NoDiscard`, `SensitiveParameter`, `AllowDynamicProperties`,
`ReturnTypeWillChange`, `DelayedTargetValidation`) come with Core's stub,
generated from PHP's reflection like the rest of it, with their
constants, properties and constructors.

## The extensions so far

| Crate | PHP extension | What it has |
|---|---|---|
| `nphp_ext_core` | Core | `strlen()`, `strcmp()` and friends, `get_resource_type()`, `get_resource_id()`, `get_resources()`; `WeakReference` and `WeakMap` (`weak_reference.rs`, ported from php-src's `zend_weakrefs.c`: objects held through weak handles; a `WeakMap` drops the entries of freed objects the next time it is used, where php-src drops them as the object is freed); the engine runs the rest of Core itself (`debug_backtrace()`, `debug_print_backtrace()`, `defined()`, ...) |
| `nphp_ext_standard` | standard | strings, `sprintf()` and `number_format()`, math and `round()`, arrays and sorting, `var_export()`, `print_r()`, `serialize()`/`unserialize()`, HTML entities and `strip_tags()`, URLs, base64, `md5()`/`sha1()`/`crc32()`, files by path, streams (`fopen()` and the `f*()` functions, `php://memory`, `php://temp`, `php://input`, `php://output`, `php://stdin`/`stdout`/`stderr`, `data:`, `file://`, stream contexts, `opendir()` and `dir()`, `stream_select()`; see Streams), other programs (`exec()`, `system()`, `passthru()`, `shell_exec()`, `proc_open()` and the `proc_*()` functions, `popen()`, `escapeshellarg()`), `glob()`, `pack()`/`unpack()`, CSV, `sscanf()`, passwords and `crypt()`, `getimagesize()` and `getimagesizefromstring()` (ported from php-src's `image.c`: every format it knows, TIFF, JPEG 2000, IFF, WBMP, XBM, ICO, WebP, SWF and compressed SWF, AVIF and HEIF through a port of its libavifinfo, and SVG through libxml2's reader when ext-libxml is built, with `bits`, `channels` and `mime` as PHP gives them), `iptcparse()` and `iptcembed()` (`iptc.c`), `version_compare()`, `assert()` (the compiler skips the call when `zend.assertions` is off and passes the assertion's source text as its description, where php-src prints the expression back with `zend_ast_export()`), the request and environment functions, `getopt()` (`php_getopt()`'s rules, on the request's own `$_SERVER['argv']`), `mail()` (ported from php-src's `mail.c`: the message goes through `/bin/sh -c` to `sendmail_path`'s standard input, with `mail.add_x_header`, `mail.log` (a file, dated in UTC as `error_log()`'s lines are, or syslog), `mail.force_extra_parameters`, `mail.cr_lf_mode` and `mail.mixed_lf_and_crlf`, header arrays and their checks, and sendmail's exit status as warnings), the DNS functions (`dns_get_record()`, `checkdnsrr()`, `getmxrr()`; see Streams) and the protocol and service lookups |
| `nphp_ext_random` | random | the `Random\Randomizer` and its engines (Mt19937, PcgOneseq128XslRr64, Xoshiro256StarStar, Secure), `mt_rand()`, `rand()`, `random_int()`, `random_bytes()`; standard's `shuffle()`, `array_rand()` and `str_shuffle()` use it |
| `nphp_ext_pcre` | pcre | the `preg_*` functions on PCRE2, with PHP's pattern syntax, modifiers, errors and limits (`pcre.backtrack_limit`, `pcre.recursion_limit`, `pcre.jit`) |
| `nphp_ext_json` | json | `json_encode()`, `json_decode()`, `json_validate()`, `JsonSerializable`, `JsonException` |
| `nphp_ext_ctype` | ctype | the `ctype_*()` checks in the C locale |
| `nphp_ext_hash` | hash | all 60 `hash_algos()`, HMAC, `HashContext`, `hash_pbkdf2()`, `hash_hkdf()` |
| `nphp_ext_filter` | filter | `filter_var()` and the validation and sanitizing filters |
| `nphp_ext_date` | date | `time()`, `date()`/`gmdate()` with every format character, `strtotime()`, `mktime()`, `checkdate()`, `idate()`, `getdate()`, `localtime()`, `strftime()`, `date_parse()`, the sun functions, every `timezone_*()` and `date_*()` function; `DateTime`, `DateTimeImmutable`, `DateTimeZone`, `DateInterval`, `DatePeriod` and the PHP 8.3 date exceptions; the `date.timezone` setting (UTC by default). Ported from php-src's `php_date.c` on php-src's own timelib |
| `nphp_ext_mbstring` | mbstring | every `mb_*()` function, `mb_send_mail()`, `mb_parse_str()` and `mb_output_handler()`: measuring, searching, cutting and padding text in any of libmbfl's 80-odd encodings, case mapping with Unicode's full and simple rules, terminal widths, `mb_convert_encoding()` and `mb_detect_encoding()`, `mb_check_encoding()`, `mb_scrub()`, `mb_trim()`, MIME headers, kana and numeric entities; the `mbstring.*` settings, which follow `default_charset` and `internal_encoding` as in PHP. Ported from php-src's `mbstring.c` on php-src's own libmbfl; the `mb_ereg*()` functions (`mb_ereg()`, `mb_ereg_replace()`, `mb_ereg_replace_callback()`, `mb_split()`, `mb_ereg_match()`, the `mb_ereg_search*()` API, `mb_regex_encoding()`, `mb_regex_set_options()`) on the bundled Oniguruma, ported from php-src's `php_mbregex.c` (`mb_regex.rs`, feature `mbregex`, on by default): the pattern cache, the option letters and syntaxes, the regex encoding that follows the internal encoding setting, and the `mbstring.regex_stack_limit` and `mbstring.regex_retry_limit` limits |
| `nphp_ext_iconv` | iconv | every `iconv_*()` function and `iconv()`: conversion (with `//IGNORE` and `//TRANSLIT`), `iconv_strlen()`, `iconv_substr()`, `iconv_strpos()`, `iconv_strrpos()`, MIME header encoding and decoding, the deprecated `iconv.*` settings, and the `convert.iconv.<from>.<to>` / `convert.iconv.<from>/<to>` stream filters. Ported from php-src's `iconv.c` on the C library's `iconv(3)`, as PHP builds it. Not yet: `ob_iconv_handler`, which PHP registers as an output handler name, not a function (nphp's output buffers take only callables) |
| `nphp_ext_zlib` | zlib | `gzcompress()`, `gzdeflate()`, `gzencode()`, `zlib_encode()` and their decoders, `deflate_init()`/`deflate_add()` and `inflate_init()`/`inflate_add()` (with dictionaries, windows and strategies) on `DeflateContext` and `InflateContext`, `gzopen()`, `gzfile()`, `readgzfile()` and the `gz*()` aliases of the file functions, the `compress.zlib://` wrapper, the `zlib.deflate`/`zlib.inflate` stream filters, `ob_gzhandler()` (as a function for `ob_start()`), `zlib_get_coding_type()` and the constants. Ported from php-src's `ext/zlib` on the bundled zlib. Not yet: `zlib.output_compression` starting its handler (only the settings exist; the output buffers have no internal handlers) |
| `nphp_ext_zip` | zip | `ZipArchive` with every method of PHP 8.5 (`open()` with each flag, `close()`, `count()`, adding from strings, files, globs and patterns with their options, `extractTo()`, `getFromName()`/`getFromIndex()`, `getStream()`/`getStreamName()`/`getStreamIndex()`, the stat, locate, name, rename, delete and `unchange*()` methods, archive and entry comments, external attributes, compression and modification times, PKWARE encryption and passwords, archive flags, progress and cancel callbacks, `getStatusString()`, the `isCompressionMethodSupported()`/`isEncryptionMethodSupported()` checks and the constants), its computed properties (`numFiles`, `status`, `statusSys`, `lastId`, `filename`, `comment`, read only), the `zip://archive.zip#entry` wrapper (read only, with the `zip` `password` context option and `fstat()`) and the deprecated `zip_open()`, `zip_read()` and `zip_entry_*()` functions. Ported from php-src's `ext/zip` on the bundled libzip. An archive still open when its object goes away is written then, with its callbacks, as in PHP. Not yet: WinZip AES encryption, bzip2, xz and zstd (the bundled libzip is built without them), `open_basedir` (nphp has no such setting) |
| `nphp_ext_gd` | gd | `GdImage` and `GdFont`, every function of PHP 8.5's gd that a build with PNG, JPEG and WebP support has: `imagecreate()`/`imagecreatetruecolor()`, reading GIF, PNG, JPEG, WebP, BMP, WBMP, XBM, TGA, GD and GD2 (`imagecreatefrom*()`, `imagecreatefromstring()`) and writing GIF, PNG, JPEG, WebP, BMP, WBMP, XBM, GD and GD2 to the output, a file or a stream, colours and palettes, pixels, lines, rectangles, arcs, ellipses, polygons, fills, styles, brushes and tiles, the five built-in fonts and `imageloadfont()`, `imagecopy*()` (`imagecopyresampled()` included), `imagescale()`, `imagerotate()`, `imagecrop()`/`imagecropauto()`, `imageflip()`, `imagefilter()` with every filter, `imageconvolution()`, `imageaffine()` and the matrix functions, clipping, resolution, interpolation, `gd_info()`, `imagetypes()`, the `IMG_*`, `GD_*` and `PNG_*` constants and `gd.jpeg_ignore_warning`. Ported from php-src's `ext/gd/gd.c` on the libgd php-src bundles (`GD_BUNDLED` is 1). Not built, as in a PHP configured without them: FreeType (`imagettftext()`, `imagettfbbox()`, `imagefttext()`, `imageftbbox()`), XPM (`imagecreatefromxpm()`) and AVIF (`imageavif()`, `imagecreatefromavif()`) |
| `nphp_ext_exif` | exif | php-src's `ext/exif/exif.c` (PHP 8.5.13) ported step for step: `exif_read_data()` of JPEG, TIFF (Intel and Motorola) and HEIF files with every section, the maker notes of all php-src's vendor tables, thumbnails (`exif_thumbnail()`, rebuilt TIFF thumbnails included), `UserComment` and Windows XP text converted through mbstring's libmbfl per the `exif.*` settings, `exif_imagetype()` (standard's `php_getimagetype()` port) and `exif_tagname()`. The file is read whole through FileAccess or the stream layer and parsed from memory; php-src's pointers into file sections become checked offsets, keeping every `exif_offset_info` check, its message, tag and nesting limits and its `memory_limit` behaviour, so hostile files can't crash it (differential tests fuzz truncated and corrupted images) |
| `nphp_ext_ftp` | ftp | every `ftp_*()` function and the `FTP\Connection` class, ported from php-src's `ext/ftp` (`ftp.c`, `php_ftp.c`): the control connection on its own socket (no stream resource, as in php-src), explicit FTPS (`ftp_ssl_connect()`: `AUTH TLS`, `PBSZ 0`, `PROT P`, the control session reused on data connections, no certificate checks, as in PHP), passive (`PASV`, `EPSV` on IPv6, `FTP_USEPASVADDRESS`) and active (`PORT`, `EPRT`) data connections, ASCII and binary transfers, resume and `FTP_AUTOSEEK`, `FTP_TIMEOUT_SEC`, the non-blocking `ftp_nb_*()` transfers, `ftp_mlsd()`, `ftp_alloc()`, `ftp_raw()` and every warning, `ValueError` and `TypeError` of php-src; local files go through the stream layer, so `ftp_fget()`/`ftp_fput()` take any stream |
| `nphp_ext_intl` | intl | ported from php-src's `ext/intl` on the bundled ICU: the `intl_*()` error functions and `intl.*` settings, `IntlException`, `Locale::getDefault()`/`setDefault()`, `Normalizer` (all forms, NFKC_CF included), `NumberFormatter`, `Collator`, `IntlDateFormatter` (time zones as names or `DateTimeZone`, Gregorian and traditional calendars), `Transliterator`, `Spoofchecker` (UTS #39 checks: `isSuspicious()`, `areConfusable()`, checks, restriction levels, allowed locales and characters, highly restrictive by default as in PHP), `idn_to_ascii()`/`idn_to_utf8()` (UTS #46) and the `grapheme_*()` functions, each with its procedural functions. Not yet: `IntlCalendar`, `IntlTimeZone`, `MessageFormatter`, `ResourceBundle`, the break iterators, `IntlChar`, `UConverter`, `IntlListFormatter`, `IntlDatePatternGenerator` and the rest of `Locale` |
| `nphp_ext_curl` | curl | every `curl_*()`, `curl_multi_*()` and `curl_share_*()` function (`curl_share_init_persistent()` included), `CurlHandle`, `CurlMultiHandle`, `CurlShareHandle`, `CurlSharePersistentHandle`, `CURLFile`, `CURLStringFile` and the constants: every option php-src handles, PHP callables as `CURLOPT_WRITEFUNCTION`, `HEADERFUNCTION`, `READFUNCTION`, `PROGRESSFUNCTION`, `XFERINFOFUNCTION`, `PREREQFUNCTION` and `DEBUGFUNCTION` (called while libcurl runs, through the context the running curl function lends: `callback_context.rs`), PHP streams as `CURLOPT_FILE`, `CURLOPT_WRITEHEADER`, `CURLOPT_INFILE` and `CURLOPT_STDERR` (a `fopencookie()` `FILE *` writing to the stream, as php-src's stdio cast), `CURLOPT_POSTFIELDS` arrays as multipart/form-data with `CURLFile` parts read through PHP streams. Ported from php-src's `interface.c`, `multi.c`, `share.c` and `curl_file.c` on the bundled libcurl. A callback that throws leaves its exception for when the curl function returns, as in PHP; `exit()` in a callback stops the transfer. Lists and MIME parts an option replaces are freed only once no transfer of the handle can still read them (php-src frees them at once). Not built in: protocols other than HTTP and HTTPS (`file://`, FTP, ...), HTTP/2 and HTTP/3 (no nghttp2), IDN, brotli, zstd and PSL; a server push callback is accepted but never called (pushes need HTTP/2) |
| `nphp_ext_openssl` | openssl | every `openssl_*()` function of PHP 8.5 and the `OpenSSLCertificate`, `OpenSSLCertificateSigningRequest` and `OpenSSLAsymmetricKey` classes, on the bundled OpenSSL 3.5: certificates (`openssl_x509_read()`, `_parse()`, `_export()`, `_fingerprint()`, `_checkpurpose()` against CA files and folders, `_verify()`, `_check_private_key()`), CSRs and their `openssl.cnf` settings (`openssl_csr_new()`, `_sign()`, `_export()`, `_get_subject()`, `_get_public_key()`, the config, section, extension, OID and default-DN handling), keys (`openssl_pkey_new()` from settings or from RSA, DSA, DH, EC and X25519/Ed25519/X448/Ed448 parts, `_export()` with passphrases and ciphers, `_get_public()`, `_get_private()`, `_get_details()`, `openssl_pkey_derive()`, `openssl_dh_compute_key()`), ciphers (`openssl_encrypt()`/`_decrypt()` with php-src's IV and key fix-ups and warnings, GCM, CCM, OCB and ChaCha20-Poly1305 tags and AAD, raw and base64 data, `openssl_cipher_iv_length()`, `_key_length()`, `openssl_get_cipher_methods()`), digests and `openssl_pbkdf2()`, signatures (`openssl_sign()`/`_verify()` with PSS), RSA encryption (`openssl_public_encrypt()` and the others, OAEP with a digest), `openssl_seal()`/`_open()`, PKCS#12, PKCS#7 and CMS (sign, verify, encrypt, decrypt, read; PEM, DER and S/MIME), SPKAC, `openssl_random_pseudo_bytes()`, `openssl_error_string()` (php-src's ring of 16 errors), `openssl_get_cert_locations()`, and `openssl.cafile`, `openssl.capath` and `openssl.libctx`. Ported from php-src's `ext/openssl` (`openssl.c`, `openssl_backend_common.c`, `openssl_backend_v3.c`). TLS socket streams (`tls_socket.rs`, ported from php-src's `xp_ssl.c` on the bundled libssl): the `ssl://`, `tls://` and `tlsv1.0://` ... `tlsv1.3://` transports and `tcp://`, `stream_socket_enable_crypto()` for clients and servers with every `STREAM_CRYPTO_METHOD_*`, the `ssl` context options (`verify_peer`, `verify_peer_name`, `peer_name`, `allow_self_signed`, `verify_depth`, `cafile`, `capath`, `local_cert`, `local_pk`, `passphrase`, `peer_fingerprint`, `SNI_enabled`, `SNI_server_certs`, `ciphers`, `security_level`, `min_proto_version`, `max_proto_version`, `crypto_method`, `alpn_protocols`, `capture_peer_cert`, `capture_peer_cert_chain`, `disable_compression`, `no_ticket`, `honor_cipher_order`, `dh_param`, `reneg_limit`, `reneg_window`), the default CA of `openssl.cafile`/`openssl.capath` or OpenSSL's, non-blocking handshakes, php-src's warnings ("SSL operation failed with code 1. OpenSSL Error messages: ...", "Failed to enable crypto", "Peer certificate CN=... did not match ..."), the `crypto` entry of `stream_get_meta_data()`, and decrypted bytes waiting in libssl counting as readable for `stream_select()`; `https://` and `ftps://` are registered here. When a server's renegotiation limit is exceeded, the `reneg_limit_callback` context option is called with the stream and decides whether the connection stays open, as in php-src. Not yet: `openssl_password_hash()` (php-src builds it only with Argon2 in OpenSSL 3.2+, not in the reference image); `open_basedir` checks |
| `nphp_ext_fileinfo` | fileinfo | `finfo` (`__construct()`, `file()`, `buffer()`, `set_flags()`), `finfo_open()`, `finfo_file()`, `finfo_buffer()`, `finfo_set_flags()`, `finfo_close()`, `mime_content_type()` (paths and open streams) and the `FILEINFO_*` constants, on the libmagic php-src bundles and its compiled magic database: descriptions, MIME types and encodings, extensions, Apple codes, `FILEINFO_CONTINUE`, and magic files given as a path. Files are read through nphp's streams (wrappers included), the end of a plain file too. Ported from php-src's `ext/fileinfo` |
| `nphp_ext_phar` | Phar | the `phar://` wrapper (reading and writing entries, `include` through it with the archive's own `__FILE__`, `stat()` and the file tests, `opendir()`/`scandir()`, `unlink()`, `rename()`, `mkdir()`, `rmdir()`), running a `.phar` file (`nphp app.phar`: the stub, `__HALT_COMPILER();`, `Phar::mapPhar()`, `Phar::running()`, `Phar::interceptFileFuncs()`), the `.phar` format (manifest, aliases, metadata, per-file gzip, MD5/SHA-1/SHA-256/SHA-512 signatures, the default stub) read and written again, `Phar`, `PharData`, `PharFileInfo` (on SPL's `RecursiveDirectoryIterator` and `SplFileInfo`, as in php-src) and `PharException`, `phar.readonly` and `phar.require_hash` (which can be turned off at run time only when they were off at startup). Ported from php-src's `ext/phar`. Not yet: tar- and zip-based archives (they fail to open with a "not supported yet" error), bzip2 (no bz2 extension, as a PHP built without it), OpenSSL signatures (they don't go through the openssl extension yet: they fail with "openssl not loaded", and `Phar::getSupportedSignatures()` doesn't list OpenSSL), `Phar::webPhar()`, `Phar::mount()`, `convertToExecutable()`/`convertToData()`/`compress()`, and the file functions' interception for relative paths |
| `nphp_ext_reflection` | Reflection | `ReflectionClass`, `ReflectionObject`, `ReflectionMethod`, `ReflectionFunction`, `ReflectionParameter`, `ReflectionNamedType`, `ReflectionUnionType`, `ReflectionIntersectionType`, `ReflectionProperty`, `ReflectionClassConstant`, `ReflectionException`, `Reflector` and `Reflection::getModifierNames()`, attributes (`getAttributes()` on every reflector, with name and `IS_INSTANCEOF` filters; `ReflectionAttribute` with `getArguments()` and `newInstance()`, checked as php-src checks it), `ReflectionEnum`, `ReflectionEnumUnitCase` and `ReflectionEnumBackedCase`, `ReflectionGenerator`, `ReflectionFiber` (with their traces), `ReflectionReference`, `ReflectionConstant`, `ReflectionExtension` (`getExtension()` on functions and classes), the property hook methods (`getHooks()`, `getHook()`, `getRawValue()`, `setRawValue()`), `getTraitAliases()` and lazy objects (`newLazyGhost()`, `newLazyProxy()`, `resetAsLazyGhost()`, `resetAsLazyProxy()`, `initializeLazyObject()`, `skipLazyInitialization()`, ...), and the `__toString()` exports (php-src's text for classes, enums, functions, methods, parameters, properties, constants and attributes), on the engine's descriptions (see "Declared code, as data"). Not yet: `ReflectionExtension::info()` and `ReflectionExtension::__toString()` |
| `nphp_ext_spl` | SPL | `class_implements()`, `class_parents()`, `class_uses()`, `iterator_to_array()`, `iterator_count()`, `iterator_apply()`, `spl_object_id()`, `spl_object_hash()`; the interfaces `RecursiveIterator`, `OuterIterator`, `SeekableIterator`, `SplObserver` and `SplSubject`; the data structures `SplDoublyLinkedList`, `SplQueue`, `SplStack`, `SplHeap`, `SplMinHeap`, `SplMaxHeap`, `SplPriorityQueue`, `SplFixedArray` and `SplObjectStorage`, ported from php-src's `spl_dllist.c`, `spl_heap.c`, `spl_fixedarray.c` and `spl_observer.c` (a heap calls a user `compare()` in the same order as PHP); `ArrayObject`, `ArrayIterator` and `RecursiveArrayIterator` (`spl_array.c`; with `ARRAY_AS_PROPS`, `$ao->p` works on the element `p`, but `$ao->p[] = 1` doesn't change it in place yet); the iterators of `spl_iterators.c` (`IteratorIterator`, the filter, limit, caching, append and regex iterators, `RecursiveIteratorIterator`, `RecursiveTreeIterator`, ...) and `MultipleIterator`, which read an inner iterator through a cursor that keeps its current value as php-src's `zend_user_iterator` does. `SplFileInfo`, `DirectoryIterator`, `FilesystemIterator`, `RecursiveDirectoryIterator` and `GlobIterator` (`spl_directory.c`), on `FileAccess`. The engine runs the `spl_autoload_*()` functions and the SPL exceptions itself. `SplFileObject` and `SplTempFileObject` (`file_object.rs`): a file opened as a stream, read line by line or CSV record by record as an iterator, with the `DROP_NEW_LINE`, `READ_AHEAD`, `SKIP_EMPTY` and `READ_CSV` flags, `seek()` and a user `getCurrentLine()` |
| `nphp_ext_pdo` | PDO | `PDO`, `PDOStatement`, `PDORow` and `PDOException` with their constants, from PHP 8.5's declarations, and `pdo_drivers()`. No driver yet (`pdo_sqlite`, `pdo_mysql`): as in a PHP with PDO and no driver, `new PDO()` throws "could not find driver". Laravel reads `PDO`'s constants while it boots |
| `nphp_mysqlnd` | mysqlnd | MySQL's client protocol in Rust, ported from php-src's `ext/mysqlnd` (`mysqlnd_wireprotocol.c`, `mysqlnd_auth.c`, `mysqlnd_connection.c`, `mysqlnd_ps.c`, `mysqlnd_ps_codec.c`, `mysqlnd_charset.c`): TCP (with TLS on the bundled OpenSSL) and unix sockets, mysql_native_password, caching_sha2_password and sha256_password, text queries, several result sets, server-side prepared statements on the binary protocol (typed parameters, long data, reset), `COM_INIT_DB`, `COM_SET_OPTION`, the charsets and their escaping. `pdo_mysql` and `mysqli` both run on it, as in PHP; the `mysqlnd` extension module itself has no functions. `COM_CHANGE_USER`. Not yet: compression, `LOAD DATA LOCAL INFILE` (refused, as mysqlnd does by default), server-side cursors (`MYSQLI_CURSOR_TYPE_READ_ONLY` is accepted but the rows come at once), the statistics (every count is 0) |
| `nphp_ext_mysqli` | mysqli | `mysqli`, `mysqli_result`, `mysqli_stmt`, `mysqli_driver`, `mysqli_warning` and `mysqli_sql_exception`, every procedural `mysqli_*()` function of PHP 8.5 and the constants, ported from php-src's `ext/mysqli` on `nphp_mysqlnd`: connecting (`new mysqli()`, `mysqli_connect()`, `mysqli_init()` and `mysqli_real_connect()` with flags, `mysqli_options()`, `mysqli_ssl_set()` and `MYSQLI_CLIENT_SSL`), buffered and unbuffered results, every fetch function (`fetch_object()` into a class with constructor arguments), field metadata, `foreach` over a result, `multi_query()`, asynchronous queries (`MYSQLI_ASYNC`, `mysqli_poll()`, `mysqli_reap_async_query()`), `mysqli_change_user()`, charsets, escaping, transactions and savepoints, warnings, prepared statements (`bind_param()` with `i`, `d`, `s` and `b`, `send_long_data()`, bind-in-execute, `bind_result()` with unbuffered or stored rows, `get_result()`, `result_metadata()`, `mysqli_execute_query()`), `mysqli_report()` (PHP 8.1's default throws `mysqli_sql_exception`), the computed properties (through `NativePropertyHandler`, with php-src's "Property access is not allowed yet" and "object is already closed" errors and `var_dump()` output) and the `mysqli.*` settings. Not yet: persistent connections (`p:host` connects as an ordinary link), `mysqli.allow_local_infile` |
| `nphp_ext_session` | session | `SessionHandlerInterface`, `SessionIdInterface`, `SessionUpdateTimestampHandlerInterface`, `SessionHandler`, the `PHP_SESSION_*` constants and `session_status()`. Not yet: PHP's own sessions (`session_start()` and the other functions, the `session.*` settings) |
| `nphp_ext_tokenizer` | tokenizer | `token_get_all()` (with `TOKEN_PARSE`), `token_name()`, `PhpToken` and the `T_*` constants with PHP 8.5's ids, on nphp's lexer: `nphp_syntax::php_token_stream` gives the tokens PHP's lexer gives (interpolated strings and heredocs split into `T_ENCAPSED_AND_WHITESPACE`, `T_CURLY_OPEN`, ...; `&` as the two `T_AMPERSAND_*` tokens; `__halt_compiler` data as `T_INLINE_HTML`). With `TOKEN_PARSE`, nphp's parser checks the code, and keywords used as names (after `::`, `->`, `function`, `const`, in trait adaptations) are `T_STRING`; parse error messages are nphp's wording |
| `nphp_ext_uri` | uri | PHP 8.5's `Uri\Rfc3986\Uri` (RFC 3986) and `Uri\WhatWg\Url` (the WHATWG URL standard), with their getters, `with*()` setters, normalization, IDNA hosts, reference resolution, `equals()`, serialization and validation errors |
| `nphp_ext_libxml` | libxml | `libxml_use_internal_errors()`, `libxml_get_errors()`, `libxml_get_last_error()`, `libxml_clear_errors()`, `LibXMLError`, `libxml_set_streams_context()`, `libxml_disable_entity_loader()`, `libxml_set_external_entity_loader()`, `libxml_get_external_entity_loader()` and the `LIBXML_*` constants, ported from php-src's `libxml.c`: libxml2's messages become warnings ("... in Entity, line: 1") or `LibXMLError`s, and every file libxml2 reads or writes goes through nphp's streams (`open_stream()`, so user wrappers and `FileAccess` apply), as php-src's I/O callbacks do. The other XML extensions run libxml2 code through `run_libxml_operation()`, which keeps the running handler's `NativeContext` for libxml2's callbacks, and free nodes no PHP object holds with `free_node_list()`. It also keeps what dom and SimpleXML share (`node_sharing.rs`, php-src's `php_libxml_ref_obj`, `php_libxml_node_ptr` and export table): one `DocumentHolder` per document, found again from the document (`DocumentHolder::find_holder()`) whichever extension wrapped it first, so the document is freed once, with the last object of either; a pin count per node SimpleXML refers to (`pin_node()`, `release_node_pin()`; `is_node_held()` is php-src's `node->_private != NULL` test, which the freeing code asks); and `register_node_export()`/`import_object_node()`, which give the node of another extension's object without a dependency between them |
| `nphp_ext_dom` | dom | the classic DOM, ported from php-src's `ext/dom`: `DOMDocument` (`load()`, `loadXML()`, `loadHTML()`/`loadHTMLFile()` on libxml2's HTML parser, `save()`, `saveXML()`, `saveHTML()`, `validate()`, `schemaValidate()`/`schemaValidateSource()`, `relaxNGValidate()`/`relaxNGValidateSource()`, `xinclude()`, `importNode()`, `adoptNode()`, `registerNodeClass()`, the `create*()` methods, ...), `DOMElement`, `DOMAttr`, `DOMText`, `DOMComment`, `DOMCdataSection`, `DOMProcessingInstruction`, `DOMEntityReference`, `DOMDocumentFragment`, `DOMDocumentType`, `DOMEntity`, `DOMNotation`, `DOMNameSpaceNode`, `DOMImplementation`, `DOMNodeList` and `DOMNamedNodeMap` (live, with `foreach`, `count()` and `$list[0]`), `DOMXPath` (with `registerPhpFunctions()` and `registerPhpFunctionNS()`) and `DOMException`. A node's `_private` field holds the id of the object that wraps it, so a node is always the same object; each object holds its document (php-src's `php_libxml_ref_obj`), and a node outside the tree is freed with its object. The properties (`nodeValue`, `childNodes`, ...) are computed by the extension through `NativePropertyHandler` (php-src's `read_property`, `write_property`, `has_property`, `unset_property`, `get_debug_info` and `read_dimension` object handlers). `dom_import_simplexml()` gives the DOM object of a SimpleXML element or attribute, in the same document. Not yet: PHP 8.4's `Dom\` namespace (`Dom\XMLDocument`, `Dom\HTMLDocument`) |
| `nphp_ext_simplexml` | SimpleXML | `SimpleXMLElement`, `SimpleXMLIterator`, `simplexml_load_string()`, `simplexml_load_file()` (through nphp's streams) and `simplexml_import_dom()`, ported from php-src's `simplexml.c`: properties are child elements, dimensions attributes or the n-th element (`$x->a[1]`, `$x['id']`), with every write (`$x->a = 'v'`, `$x->a[] = 'v'`, `$x->a->b = 'v'`, `$x->list[]->b = 'v'`, `.=`, `++`), `isset()`/`empty()`/`unset()`, `foreach` (on the object's own iterator state, as php-src's `get_iterator`), `count()`, the casts to bool, int, float and string, `==`, `clone`, the properties `var_dump()` (`__debugInfo()`), `print_r()`, `var_export()`, `(array)`, `get_object_vars()` and `json_encode()` show (`sxe_get_prop_hash()`, kept in the object until the next build as php-src does), namespaces (`children()`/`attributes()` by URI or prefix, `getNamespaces()`, `getDocNamespaces()`), `xpath()` and `registerXPathNamespace()`, `asXML()`/`saveXML()`, `addChild()` and `addAttribute()`. Each object holds its document's shared holder and pins its node (`nphp_ext_libxml`), so nodes removed by SimpleXML or DOM stay alive while an object refers to them. The class hooks into the engine through `NativePropertyHandler` and `ObjectPayload` (see Internal classes with their own object handlers). Not yet: `memory_limit` counts libxml2's own allocations, which php-src doesn't (its `oom_*` tests), `RecursiveIteratorIterator` calls `current()`/`key()` where php-src uses the object's iterator (GH-15837, GH-16808), and PHP 8.4's `Dom\XMLDocument` interop |
| `nphp_ext_xsl` | xsl | `XSLTProcessor` on the bundled libxslt, ported from php-src's `ext/xsl`: `importStylesheet()`, `transformToDoc()` (into the class given), `transformToUri()`, `transformToXml()`, parameters, `registerPHPFunctions()` and `registerPHPFunctionNS()` (PHP callbacks from XPath, all or a list), security preferences, `$doXInclude`, `$cloneDocument`, `$maxTemplateDepth`, `$maxTemplateVars` and php-src's warnings. Not yet: `setProfiling()` writes an empty file (libxslt is built without its profiler), namespace nodes reach callbacks as `null`, a cloned stylesheet document is copied by libxml2 without calling `__clone()` |
| `nphp_ext_xmlwriter` | xmlwriter | `XMLWriter` (with PHP 8.4's `toMemory()`, `toUri()` and `toStream()`) and the `xmlwriter_*()` functions, ported from php-src's `php_xmlwriter.c` on libxml2's `xmlTextWriter` (`nphp_libxml2_sys`); writing to a URI goes through nphp's streams (the libxml extension's output callback). A writer to a stream that is freed while no handler runs flushes once code runs again (`php_stream::defer_release_task()`). libxml2 2.13 reports no message for writer misuse, where the 2.9 of CI's PHP warns |
| `nphp_ext_xml` | xml | the expat-style parser on libxml2's SAX parser, as PHP builds it: `xml_parser_create()`, `xml_parser_create_ns()`, `xml_parse()`, `xml_parse_into_struct()` (which fills its variables as it parses, as php-src does), every `xml_set_*_handler()` (method names with the deprecated `xml_set_object()` too), the options (case folding, target encodings ISO-8859-1, US-ASCII and UTF-8, `XML_OPTION_SKIP_WHITE`, `XML_OPTION_SKIP_TAGSTART`, `XML_OPTION_PARSE_HUGE`), the error codes, strings and positions, and `XMLParser`. php-src's expat compatibility layer (`ext/xml/compat.c`) is kept as C in `crates/nphp_libxml2_sys/shim/nphp_xml_compat.c`; `xml.c` is ported to Rust. A handler that throws stops the handlers that follow, as in PHP. Error codes and positions are libxml2 2.13's, which can differ from a PHP linked with an older libxml2 |

Some of standard's code follows php-src closely where the exact output
depends on the algorithm:

- sorting is php-src's `zend_sort()` (a hybrid insertion sort from
  libc++), so a comparison callback sees the same calls in the same order,
  and sorts are stable as in PHP 8;
- `round()` is PHP 8.4's `_php_math_round()` (`round(1.005, 2)` is 1.01);
- the HTML entity tables are generated from php-src's `html_tables.h` by
  `tools/generate_html_table.php`;
- `strip_tags()`, `parse_url()`, `str_getcsv()`, `pack()`/`unpack()`,
  `version_compare()` and `parse_str()` follow php-src's state machines and
  their error offsets and messages.

Where PHP's output depends on an algorithm or a C library, the extensions
use the same one:

- pcre links PHP's own copy of PCRE2: `crates/nphp_pcre2_sys` holds
  php-src's `ext/pcre/pcre2lib` (PCRE2 10.44, from the `php-8.5.13` tag)
  and builds it with the same files and settings as PHP's
  `ext/pcre/config0.m4`, linked statically. Patterns compile, match and
  fail (`preg_last_error()`, the backtrack limit) exactly as in the
  reference PHP, and `PCRE_VERSION` is the library nphp really runs. When
  the reference PHP changes (`docker/Dockerfile`), replace `pcre2lib/`
  with that version's copy. CI also builds a static musl binary;
- uri links PHP's own copies of uriparser (`crates/nphp_uriparser_sys`,
  php-src's `ext/uri/uriparser`, version 1.0.3) and lexbor
  (`crates/nphp_lexbor_sys`, php-src's `ext/lexbor` with its patches,
  lexbor 2.7.0; only the URL parser and the parts it uses are built for
  now). Each has a small C file (`shim/`) that follows php-src's
  `uri_parser_rfc3986.c` and `uri_parser_whatwg.c`, so the Rust side
  never depends on the libraries' struct layouts. lexbor's parser state
  is kept per thread (PHP keeps one per request), and a URL belongs to
  the thread that made it. When the reference PHP changes, replace the
  vendored folders with that version's copies;
- date links PHP's own copy of timelib (`crates/nphp_timelib_sys`,
  php-src's `ext/date/lib` from the `php-8.5.13` tag: timelib 2022.17
  with its built-in time zone database 2026.6), built with the settings
  of php-src's `ext/date/config0.m4` (`HAVE_TIMELIB_CONFIG_H` with nphp's
  own `timelib_config.h`, `-fwrapv`). Dates parse, compute and change
  zones exactly as in the reference PHP, whatever the system's zone
  files say. A small C file (`shim/`) keeps timelib's structs out of
  Rust and holds php-src's time zone cache and the parts of
  `php_date.c` that read timelib's internals
  (`timezone_transitions_get()`); the rest of `php_date.c` is ported to
  Rust in `crates/nphp_ext_date`. When the reference PHP changes,
  replace `timelib/` with that version's copy;
- mbstring links PHP's own copy of libmbfl (`crates/nphp_libmbfl_sys`,
  php-src's `ext/mbstring/libmbfl` from the `php-8.5.13` tag, with
  `php_unicode.c` and its generated Unicode tables), built with the file
  list of php-src's `ext/mbstring/config.m4` on a small stand-in for the
  Zend headers it includes (`include/zend.h`: `zend_string`, the request
  allocator, a few macros; no AVX2 or SSE2 paths). The text algorithms of
  `mbstring.c` that never touch a PHP value (`mb_get_strlen()`,
  `mb_find_strpos()`, `mb_trim_string()`, the encoding detection, the
  MIME header and numeric entity code, ...) are copied into
  `shim/nphp_mbstring_shim.c` unchanged, behind a small C API; the
  argument checks, errors and settings of the PHP functions are Rust in
  `crates/nphp_ext_mbstring`. Text converts, detects and changes case
  exactly as in the reference PHP. libmbfl is under the LGPL 2.1, the
  copied php-src code under the PHP License 3.01 (see the crate's
  `Cargo.toml`). When the reference PHP changes, replace `mbstring/`
  with that version's copy and copy the changed parts of `mbstring.c`
  into the shim again;
- mbstring's regular expressions link Oniguruma 6.9.10 (`crates/nphp_oniguruma_sys`), the release the reference PHP links (PHP uses the system's copy), from the official archive https://github.com/kkos/oniguruma/releases/download/v6.9.10/onig-6.9.10.tar.gz (SHA-256 `2a5cfc5ae259e4e97f86b68dfffc152cdaffe94e2060b770cb827238d769fc05`, checked against the `.sha256` file of the release). `oniguruma/` holds the sources `src/Makefile.am` builds into `libonig` (without the POSIX API), unchanged, with its BSD-2-Clause licence (`COPYING`); `config.h` is written by hand, so the build runs no autotools and works on glibc and musl. `MB_ONIGURUMA_VERSION` reports the linked version. To update, replace the files of `oniguruma/` (keeping `config.h`) and change the version in the crate's `Cargo.toml`, `README.md` and `config.h`;
- iconv calls the C library's `iconv(3)`, as php-src does (glibc's for
  the reference PHP, so `ICONV_IMPL` is "glibc"; on a musl build it is
  musl's, and `ICONV_IMPL` is "unknown", as for a PHP built there).
  php-src's `iconv.c` is ported to Rust step for step
  (`crates/nphp_ext_iconv`): it counts and searches by converting to
  UCS-4 one character at a time, works around glibc's `//IGNORE` the same
  way (the `config.m4` check, run once), and its MIME header scanner keeps
  php-src's states and quirks. `LC_CTYPE` is C.UTF-8, as PHP sets it at
  startup, so `//TRANSLIT` gives PHP's results;
- zlib links its own copy of zlib (`crates/nphp_zlib_sys`: zlib 1.4, the
  release of https://zlib.net/, `zlib-1.4.tar.xz` checked against its
  published SHA-256), built statically with the files and settings of
  zlib's own `configure` (so it builds for musl too); `ZLIB_VERSION` is
  the version nphp really runs. Its headers are exported to crates that
  build C code against it (libzip, curl) as `DEP_NPHP_ZLIB_INCLUDE`.
  Compressed output is byte for byte the same as the reference PHP's
  (zlib 1.3.1 there). php-src's `zlib.c`, `zlib_filter.c` and
  `zlib_fopen_wrapper.c` are ported to Rust (`crates/nphp_ext_zlib`);
  gzip files are read and written by zlib's own `gz*()` functions on a
  duplicate of the inner stream's descriptor, as in php-src. To update
  zlib, replace `zlib/` with the same files of a newer release;
- libxml, dom, xml and xmlwriter link libxml2 2.13.9 (`crates/nphp_libxml2_sys`, the release
  tarball from download.gnome.org, checked against its published sha256), built statically with
  `cc` with no network, zlib, lzma, ICU, catalogs or modules; encodings beyond libxml2's built-in
  ones go through the C library's `iconv(3)`. A small C file (`shim/`) holds what Rust can't do
  (libxml2's variadic error callbacks, its thread-local settings) and the parser structs' fields.
  CI's reference PHP links Debian's libxml2 2.9.14, so some libxml2 messages (and
  `LIBXML_VERSION`) differ from it; the differential tests avoid those texts;
- xsl links libxslt 1.1.45 and libexslt 0.8.25 (`crates/nphp_libxslt_sys`, the release
  tarball from download.gnome.org, checked against its published sha256), built statically with
  `cc` against the bundled libxml2 (its configure script asks for libxml2 2.15.1, but the sources
  build and link against 2.13.9), without gcrypt (no EXSLT `crypto:` functions), the debugger,
  the profiler or plugin modules;
- intl links ICU4C 79.1 (`crates/nphp_icu_sys`, `icu4c-79.1-sources.tgz` from ICU's GitHub
  release, checked against its SHASUM512.txt, whose GPG signature is the ICU release key's):
  the common and i18n libraries built statically as C++17 with `cc`, and the full, untrimmed data
  file (`icudt79l.dat`) embedded in the binary and handed to ICU with `udata_setCommonData()`.
  Function names aren't versioned (`U_DISABLE_RENAMING`). Building it needs a C++ compiler for
  the target, so CI's static musl build runs in Alpine. CI's and the local reference PHP link
  other ICU versions (78.2 locally), so the differential tests avoid output that changes with
  ICU's locale data;
- zip links its own copy of libzip (`crates/nphp_libzip_sys`: libzip
  1.12.1, the release of https://libzip.org/, `libzip-1.12.1.tar.xz`
  checked against the SHA-256 GitHub publishes for the release asset),
  built statically on the bundled zlib with the files of its CMake build
  for Linux and a hand-written `config.h` and `zipconf.h` (glibc and
  musl), without bzip2, xz, zstd and the AES crypto backends;
  `ZipArchive::LIBZIP_VERSION` is the version nphp really runs (the stub
  generator's `--constant-value`). php-src's `php_zip.c` and
  `zip_stream.c` are ported to Rust (`crates/nphp_ext_zip`). As in
  php-src, libzip opens and writes archives itself, by path (made
  absolute against the current directory, as `expand_filepath()` does);
  what `extractTo()` writes and what `addGlob()` and `addPattern()` look
  for go through the file access and the streams. The properties php-src's
  handlers compute aren't declared in the stub (`--skip-property`): the
  payload computes them (`read_missing_property()`,
  `collect_shown_element_items()`). An archive whose object and streams
  are gone is closed by the engine (`php_stream::defer_native_close()`),
  so its progress callbacks run and a failed write warns. To update
  libzip, see `crates/nphp_libzip_sys/README.md`;
- curl links its own libcurl (`crates/nphp_curl_sys`: curl 8.23.0, the
  release of https://curl.se/, `curl-8.23.0.tar.gz` checked against its
  published SHA-256 and signature), built statically with `cc` from a
  hand-written `config/curl_config.h` (what curl's `configure` finds on
  Linux, for glibc and musl): HTTP and HTTPS only, zlib from
  `nphp_zlib_sys` for `Content-Encoding`, the threaded resolver, Unix
  sockets. TLS is curl's rustls backend on the `rustls-ffi` crate 0.15.7
  (the version curl 8.23.0 asks for) with the `ring` crypto provider, all
  Rust and C built by Cargo, so there is no OpenSSL, CMake or system
  libcurl to find. Without `CURLOPT_CAINFO`/`CURLOPT_CAPATH` (or
  `curl.cainfo`), certificates are checked against the system's store
  through rustls' platform verifier, wherever the distribution keeps it;
  `curl_getinfo()` reports Debian's paths (`/etc/ssl/certs/...`), as the
  reference PHP does. The `.c` files that compile to nothing with this
  configuration are left out. `curl_version()`, error texts and some
  option results are this libcurl's, not the reference PHP's (its
  system libcurl is older and has more protocols). To update libcurl,
  replace `curl/` with the same files of a newer release and check the
  configuration and the rustls-ffi version against curl's
  `docs/RUSTLS.md`;
- openssl links its own OpenSSL (`crates/nphp_openssl_sys`: OpenSSL
  3.5.10, the current LTS release, `openssl-3.5.10.tar.gz` checked
  against the SHA-256 both GitHub and openssl.org publish), built with
  OpenSSL's own `Configure` and `make` (so `perl` and `make` are needed,
  as in the Docker image and on CI's runners) as a static libcrypto
  without the command line tool, tests, documentation, engines and
  loadable modules, with Debian's algorithm set (`no-idea no-mdc2
  no-rc5`), so `openssl_get_cipher_methods()` and the error strings are
  those of the reference PHP's Debian OpenSSL 3.5. `OPENSSLDIR` is
  Debian's `/usr/lib/ssl`, so `openssl.cnf` and the CA store are found
  where the reference PHP finds them. A little C (`glue/`) reaches
  OpenSSL's structures (GENERAL_NAME, SPKAC, PKCS7). php-src's
  `ext/openssl` is ported to Rust (`crates/nphp_ext_openssl`), with its
  library context (`openssl.libctx=custom` loads the system's
  `openssl.cnf` in a context of its own). The files php-src opens with
  `BIO_new_file()` (`file://` keys and certificates, the S/MIME files,
  PKCS#12 and key exports) go through nphp's file access; CA files and
  folders of `$ca_info` are read by OpenSSL itself, as in php-src.
  `OPENSSL_VERSION_TEXT`/`_NUMBER` and `phpinfo()` give the bundled
  version, not the reference PHP's (3.5.9). Comparing two
  `OpenSSL*` objects with `==` follows the default object comparison
  (php-src makes them uncomparable). To update OpenSSL, see
  `crates/nphp_openssl_sys/README.md`;
- fileinfo links the libmagic php-src bundles (`crates/nphp_libmagic_sys`:
  `ext/fileinfo/libmagic` of PHP 8.5.13, file 5.46, with its compiled
  magic database `data_file.c`), built with `cc` as php-src's
  `config.m4` builds it, on a shim of the PHP API it calls (`shim/`:
  memory, `zend_string`, PCRE on the bundled PCRE2 with php-src's
  backtrack and recursion limits, and streams and `stat()` through
  callbacks the extension sets, so libmagic reads through nphp's
  streams). The one change to libmagic: softmagic.c's regex test asks the
  shim for the first match instead of building PHP arrays. libmagic's
  fatal errors end the call, not the process; its memory isn't counted
  against `memory_limit`. The shim's per-call state (the stream being
  read, the fatal-error jump) is thread-local and its pattern cache is
  locked, so `nphp fpm`'s and `nphp serve`'s worker threads can run
  fileinfo at once (see
  [10-web-server.md](10-web-server.md#concurrency));
- gd links the copy of libgd php-src bundles (`crates/nphp_libgd_sys`:
  `ext/gd/libgd` of PHP 8.5.13; see its README for why that copy and not
  libgd 2.3.3) on libpng 1.6.59 (`crates/nphp_libpng_sys`), libjpeg-turbo
  3.2.1 (`crates/nphp_libjpeg_sys`, the libjpeg v6b API, without its SIMD
  code, which needs nasm) and libwebp 1.6.0 (`crates/nphp_libwebp_sys`),
  each from its project's release archive checked against the published
  checksum or signature, built statically with `cc` on the bundled zlib.
  A small `php.h` shim (`shim/`) gives the copy what it takes from PHP:
  its `emalloc()` calls go to Rust's allocator, so images count towards
  `memory_limit` and pixel rows are allocated "fallibly" as in php-src.
  libgd's messages (php-src's `php_gd_error_method()`) are formatted by
  nphp's C glue and reported by the function that called libgd. Files are
  read through nphp's streams into memory and decoded from there; written
  images are made in memory and then sent to the output, the file or the
  stream. Compared with Ubuntu's PHP (libgd 2.3.3, libjpeg-turbo with
  SIMD, the system's libpng and libwebp), the decoded pixels are the same,
  and so are the PNG, WebP, BMP and WBMP files; JPEG files differ only in
  the comment gd writes, which names the libjpeg API version (v62 here and
  with Debian's libjpeg62-turbo, as in CI's image; v80 with Ubuntu's
  libjpeg-turbo8). GIF output and some filters differ between the two libgd
  copies; nphp gives the bundled copy's, as the official PHP builds do.
  Without the SIMD code, JPEG is slower: on a 1600x1200 image, encoding
  takes about 18 ms against php's 7 ms and decoding about 11 ms against
  7 ms (resampling, plain C in both, 28 ms against 23 ms);
- json's decoder follows php-src's re2c scanner and bison grammar token by
  token, so a malformed document gets PHP's error code (a mismatched
  bracket is `JSON_ERROR_STATE_MISMATCH`, an unterminated string
  `JSON_ERROR_CTRL_CHAR`), and objects are made in PHP's order;
- random's engines and range functions are php-src's, so a seeded
  `mt_rand()`, `shuffle()` or `Randomizer` gives PHP's sequence;
- Tiger, Snefru and HAVAL are ported from php-src (their S-boxes are
  generated from php-src's headers by `tools/generate_hash_table.php`);
  the other hashes are RustCrypto's and xxhash-rust's.

php-src's own tests for each of these extensions (`ext/standard/tests`,
`ext/pcre/tests`, `ext/json/tests`, `ext/ctype/tests`, `ext/hash/tests`,
`ext/random/tests`, `ext/filter/tests`, `ext/uri/tests`, `ext/spl/tests`,
`ext/date/tests`, `ext/mbstring/tests`, `ext/iconv/tests`,
`ext/reflection/tests`, `ext/tokenizer/tests`, `ext/zlib/tests`, `ext/libxml/tests`, `ext/dom/tests`,
`ext/xml/tests`, `ext/xmlwriter/tests`, `ext/zip/tests`, `ext/curl/tests`, `ext/phar/tests`,
`ext/openssl/tests`, `ext/fileinfo/tests`, `ext/gd/tests`) run in CI with the other php-src
tests. Most of curl's start a `php -S` server and wait for it with
`fsockopen()`, which nphp doesn't have yet, and many read `file://` URLs,
which the bundled libcurl doesn't support; `tools/compare_phpt.py` runs
each test in a process group of its own and kills what it leaves
running, so a server a failed test started doesn't hang the run.

## The php command line

`nphp` takes PHP's own command-line syntax (php-src's `sapi/cli`), so
tools that start `php` (Composer, PHPUnit, artisan, anything that reads
`PHP_BINARY`) can start nphp instead. The parts:

- **Options** (`crates/nphp_cli/src/php_cli.rs`): a port of
  `php_getopt()` and of `php_cli.c`'s two passes, with PHP's messages and
  exit codes: `nphp file.php args`, `-f`, `--`, `-r`, `-B`/`-R`/`-F`/`-E`
  (`$argn`, `$argi`), `-l` (`No syntax errors detected in ...`,
  `Errors parsing ...`, exit 255), `-d`, `-c`, `-n`, `-v` (a first line
  as PHP's, `PHP 8.5.13 (cli) (built: ...)`, then `Built by nphp ...`),
  `-m`, `-i` (`phpinfo()` as text), `--ini`, `-h`. `-a` says, as a PHP
  built without readline does, that it needs readline. `-s`, `-w`, `--rf`,
  `--rc`, `--re`, `--rz`, `--ri` and `--ini=diff` exit with code 3 (not
  supported yet). nphp's own commands (`run`, `lex`, `parse`, `check`,
  `-V`) stay. The main script's `#!` line is skipped, as with
  `CG(skip_shebang)` (not in included files), and `PHP_BINARY` is the
  `nphp` binary's real path.
- **Configuration files** (`ini_loading.rs`): `php.ini` is found as
  php-src's `php_init_config()` finds it (`-c`, `PHPRC`, the binary's
  folder, then `/usr/local/etc/php`, each for `php-cli.ini` then
  `php.ini`), then the `.ini` files of `PHP_INI_SCAN_DIR` (default
  `/usr/local/etc/php/conf.d`), then the CLI's own defaults
  (`html_errors=0`, `implicit_flush=1`, ...) and `-d`, which win. The
  files are read with `nphp_ext_api::ini_syntax`, a port of php-src's INI
  scanner and parser (sections, `name[]`/`name[key]`, quotes, constants,
  `${VAR}` and `${VAR:-fallback}`, the `| & ^ ~ !` expressions; the
  normal, raw and typed modes), which `parse_ini_string()` and
  `parse_ini_file()` use too. `extension=` and `zend_extension=` lines are
  skipped: nphp's extensions are built in, and `nphp -m`,
  `get_loaded_extensions()` and `extension_loaded()` list exactly those.
- **INI settings** (`crates/nphp_vm/src/script_runner/ini_directive.rs`):
  one store for the engine's settings (the table of php-src's `main.c`
  and `zend.c` with the CLI's defaults) and every loaded extension's
  `IniEntry` items, with the startup value, the access level
  (`INI_USER`, `INI_PERDIR`, `INI_SYSTEM`: `ini_set()` changes only
  `INI_USER` settings) and php-src's `on_modify` checks (quantities with
  `zend_ini_parse_quantity()`'s warnings, `memory_limit`, `precision`,
  `zend.assertions`, ...). `ini_get()`, `ini_set()`/`ini_alter()`,
  `ini_restore()`, `ini_get_all()` (sorted as PHP sorts, ignoring case;
  `core` lists every setting), `get_cfg_var()` (the php.ini and `-d`
  values), `php_ini_loaded_file()` and `php_ini_scanned_files()` read it.
  `disable_functions` removes the functions it names. The engine follows
  `error_reporting`, `display_errors` and `include_path` while it runs; `precision` changed with `ini_set()` is
  stored but not followed yet.
- **Request variables**
  (`crates/nphp_vm/src/script_runner/request_variable.rs`): the front end
  gives the VM a `SapiRequest` (`nphp_ext_api::sapi_request`); the VM
  makes `$argv`, `$argc`, `$_GET`, `$_POST`, `$_COOKIE`, `$_FILES` and
  `$_SERVER` before the script runs, and `$_ENV` and `$_REQUEST` the
  first time code uses them (`auto_globals_jit`), with
  `variables_order` and `request_order`. The compiler binds each
  auto-global a function, closure or file names to the global variable
  (a `BindGlobal` at its start), so they are visible in every scope.
- **The built-in web server** (`cli_server.rs` and
  `crates/nphp_sapi/src/http_server.rs`, `nphp -S host:port [-t
  docroot] [router.php]`): HTTP/1.1, each connection closed after its
  response, as php-src's `php_cli_server.c`; with
  `PHP_CLI_SERVER_WORKERS` above 1, that many worker threads run the
  scripts (php forks processes), so a script can call its own server
  (WordPress's WP-Cron spawn and Site Health loopback), and the
  response streams as the script writes it (see
  [10-web-server.md](10-web-server.md#nphp--s)): the path is resolved to a file (a folder's
  `index.php` or `index.html`; the rest of the path becomes `PATH_INFO`),
  `.php` files run with the request's `$_SERVER` (CGI variables and
  `HTTP_*` headers), `$_GET`, `$_POST` (form and `multipart/form-data`
  bodies), `$_FILES` (written to the temporary folder and deleted after
  the request), `$_COOKIE` and `php://input`; other files are sent with
  the MIME type of php-src's `mime_type_map.h` (`mime_type_map.rs`). A
  router script runs first for every request, and the file is served
  only when it returns `false`. The response has PHP's headers (`Host`,
  `Date`, `Connection: close`, `X-Powered-By`, the default
  `Content-type`), PHP's error pages, and the log lines on standard
  error are PHP's. `header()`, `header_remove()`, `headers_list()`,
  `setcookie()`, `setrawcookie()` and `http_response_code()` follow
  `sapi_header_op()` and `head.c` (`crates/nphp_ext_standard/src/header_function.rs`):
  a line break or NUL byte refuses the header with php-src's warning,
  the cookie checks come in php-src's order, and `http_response_code()`
  after a status line warns and keeps it; `header_register_callback()`
  is an engine function that runs its callback once, just before the
  headers go (see
  [10-web-server.md](10-web-server.md#headers-and-cookies-header_functionrs));
  on the command line they send nothing, as in PHP. `parse_str()` and the
  request variables keep `max_input_vars` and `max_input_nesting_level`
  as php-src does. The script's output
  is sent once it has run (not streamed).

`crates/nphp_cli/tests/php_cli_test.rs` runs the same command lines with
`php` and `nphp` and checks the web server;
`tests/differential_run/extension_standard/ini_*.php`,
`request_variable.php` and `extension_report.php` check the rest. php-src's
`sapi/cli/tests` folder is in the CI folder list.
