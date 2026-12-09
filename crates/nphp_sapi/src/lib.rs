//! `nphp_sapi`: the layer between a web server and the engine (php-src's
//! SAPI and its server programs).
//!
//! Every server front end runs its requests through the same pieces:
//!
//! - [`worker_pool`]: worker threads, each with its own engine state, that
//!   take jobs (connections or requests), replaced when a request panics
//!   or a worker reaches its request limit;
//! - [`request_runner`]: a script run from the shared bytecode cache;
//! - [`response_channel`]: the response streamed to the client (headers
//!   before the first output, `flush()`, `fastcgi_finish_request()`, a
//!   client that went away), through the front end's [`ResponseSink`];
//! - [`cgi_gateway`]: a request as php-fpm and php-cgi see it (the CGI
//!   variables, `cgi.fix_pathinfo`, the CGI response head);
//! - [`fastcgi_connection`]: the FastCGI protocol (`nphp fpm`,
//!   `nphp-cgi -b`);
//! - [`http_server`]: HTTP/1.1 (`nphp serve`, `nphp -S`);
//! - the operations side: [`server_scoreboard`] (what each worker does),
//!   [`status_page`] (php-fpm's status and ping pages), [`access_log`],
//!   [`slow_log`], [`server_log`] and [`server_signal`] (stop, reload and
//!   reopen the logs on php-fpm's signals).
//!
//! [`ResponseSink`]: response_channel::ResponseSink

pub mod access_log;
pub mod cgi_gateway;
pub mod fastcgi_connection;
pub mod fastcgi_record;
pub mod http_server;
pub mod http_status;
pub mod locale_state;
pub mod mime_type_map;
pub mod read_pacing;
pub mod request_runner;
pub mod response_channel;
pub mod sapi_module;
pub mod script_preparation;
pub mod server_log;
pub mod server_scoreboard;
pub mod server_signal;
pub mod slow_log;
pub mod status_page;
pub mod user_ini;
pub mod worker_pool;
