# WordPress acceptance checklist

This is what "WordPress works on nphp" means. The first goal is reached
for WordPress when every item below passes on nphp exactly as it does on
real PHP 8.5.

Pinned versions are in [00-overview.md](00-overview.md#pinned-targets).

## How the checklist is used

1. **On real PHP first.** Every item must pass on the
   [reference setup](04-reference-setup.md): an unmodified WordPress
   served by php-fpm 8.5 behind nginx, with MySQL 8. An item that fails
   there is a bug in the check or the setup, not in nphp.
2. **Then on nphp.** The same WordPress and the same checks run with nphp
   in place of php-fpm (from roadmap step 6). An item passes when the
   result matches real PHP: same status codes, same rendered pages (apart
   from times, nonces and other values that change on every request), same
   database contents.

Each item has an ID (`W01`, ...) for use in issues, commits and test
names. Every item is checked by `reference/ref.sh check`, which drives
WordPress over HTTP the way a browser does: it logs in, follows the admin's
own forms, links and AJAX calls (with their nonces), and uses the REST API
as the block editor does. WordPress is never modified to make a check
pass: no core patches, no must-use plugins, no special settings. W05, W06
and W11 need internet access, to reach wordpress.org.

## The checklist

| ID | Feature | What must work |
|---|---|---|
| W01 | Install wizard | A fresh WordPress with an empty database: `wp-admin/install.php` creates the site and the admin user, and the front page then returns 200. |
| W02 | Login | Log in through `wp-login.php` and reach the dashboard; a wrong password is rejected; logging out ends the session. |
| W03 | Block editor | The editor page (`post-new.php`) loads. Through the REST API, with a logged-in user's nonce: create a draft post made of blocks, update and publish it, and read its block markup back. The post renders on the front end. |
| W04 | Media upload | Upload a 1600×1200 JPEG and PNG through the media library (`async-upload.php`): every size WordPress generates for them (`thumbnail`, `medium`, `medium_large`, `large`, `1536x1536`) is listed by the REST API and exists on disk with the right width. |
| W05 | Plugins from wordpress.org | Search the WordPress.org plugin directory from *Plugins → Add New*, then install Classic Editor, activate, deactivate and delete it, the way the admin's buttons do. |
| W06 | Themes from wordpress.org | Install Twenty Twenty from the WordPress.org theme directory and activate it, switch back to the default theme, then delete it. |
| W07 | Permalinks | Switch to "Post name" permalinks on *Settings → Permalinks*: pretty URLs for posts, pages, categories and the REST API (`/wp-json/`) return 200, and unknown URLs return the theme's 404 page. |
| W08 | Comments | A visitor submits a comment on a post; it is held for moderation and not shown, the admin approves it, and it is shown on the post. |
| W09 | Search | `/?s=word` returns 200 and finds exactly the matching posts. (The results are read from the search's RSS feed, `/?s=word&feed=rss2`, because the theme also lists recent posts on the search page.) |
| W10 | WP-Cron | A post scheduled a minute ahead is published by WP-Cron through `wp-cron.php` once it falls due. |
| W11 | Site Health | *Tools → Site Health* shows no "critical" issue in its direct tests, and none of its REST tests (`/wp-json/wp-site-health/v1/tests/...`) is critical. |
| W12 | Front end | The front page, a single post, a page, a category archive and the RSS feed (`/feed/`) return 200 with the expected content. |

## Running the checklist on the built-in web server

`reference/ref.sh builtin php` and `reference/ref.sh builtin nphp` run the
same checks (the functions `ref.sh check` uses) with PHP's built-in web
server in place of nginx and php-fpm, so php and nphp run them the same
way. Each run copies WordPress (from `reference/wordpress/`, or `WP_SOURCE`)
into a fresh folder, creates a fresh database on the MySQL that
`ref.sh start` runs (`wp_builtin_php`, `wp_builtin_nphp`), writes its
`wp-config.php`, starts `php -S` (php started with `-n` and only the
extensions nphp has) or `nphp -S` (the binary in `target/release`, or
`NPHP`) on port 8087 or 8088 with `PHP_CLI_SERVER_WORKERS=4`, so
WordPress can call itself (the WP-Cron spawn, Site Health's loopback and
REST tests), and prints `PASS`, `FAIL` or `SKIP` for each item. W05 and
W06 install from wordpress.org, so they need the network
(`WP_SKIP_ITEMS="W05 W06"` leaves them out). The server's `mail()` goes to
a fake sendmail (`-d sendmail_path=...`) that keeps every message in the
site's `mail/` folder, and W02 also asks for a password reset on
*Lost your password?*: the e-mail must reach it with the reset link, and
the link must open the "new password" form. After the server stops,
**C01** runs WordPress from the command line with the same engine and
settings: a script that requires `wp-load.php` (reads options, schedules
an event that is due) and `wp-cron.php`, which must run the event; what
they print must be the same as under php (the last `builtin php` run's).
`builtin nphp` also compares its W04 uploads with the last `builtin php`
run's (so run php first): every size must have the same dimensions, type
and file name, and the image metadata must be the same; whether the
decoded pixels and the files' bytes are the same is reported too.

```bash
reference/ref.sh start              # MySQL (nginx and php-fpm aren't needed)
cargo build --release
reference/ref.sh builtin php
reference/ref.sh builtin nphp
```

`NPHP_REF_SITE_ROOT` puts the WordPress copies somewhere other than the
state folder under `/tmp`.

### Current results (2026-12-05, WordPress 7.1.5, MySQL 8.4, PHP 8.5.13)

| Item | php -S | nphp -S |
|---|---|---|
| W01 install wizard | PASS | PASS |
| W02 login, and the password reset e-mail | PASS | PASS |
| W03 block editor | PASS | PASS |
| W04 media upload | PASS | PASS, and the same sizes and metadata as php |
| W05 Classic Editor from wordpress.org | PASS | PASS |
| W06 Twenty Twenty from wordpress.org | PASS | PASS |
| W07 permalinks | PASS | PASS |
| W08 comments | PASS | PASS |
| W09 search | PASS | PASS |
| W10 WP-Cron | PASS | PASS |
| W11 Site Health | PASS | PASS |
| W12 front end | PASS | PASS |
| C01 command line (`wp-load.php`, `wp-cron.php`) | PASS | PASS, the same output as php |

W04 under both engines makes the same five sizes of each upload
(`thumbnail` 150x150, `medium` 300x225, `medium_large` 768x576, `large`
1024x768, `1536x1536` 1536x1152) with the same file names and metadata.
The PNG files are byte for byte the same. The JPEG files differ in gd's
comment, which names the libjpeg API version (php's Ubuntu libjpeg-turbo
says v80, nphp's v62, as Debian's PHP does), and the `medium` size's pixels
differ slightly: Ubuntu's PHP links the system libgd 2.3.3, whose
`imagecopyresampled()` computes in `float`, where the libgd PHP bundles
(which nphp builds, as the official PHP builds do) computes in `double`.

W11's `page-cache` test times three requests for the front page and
wants their median under 600 ms. nphp passes it now that a server worker
keeps WordPress's compiled files between requests and calls are cheaper
(see [Speed of a request](07-compiler-and-vm.md#speed-of-a-request)): a
front page takes about 0.55 s of CPU time (1.1 s before; php -S without
OPcache 0.04 s). That is close to the limit: on a loaded machine, or when
the requests reach workers that haven't compiled the front page's files
yet, the test can still be critical.

Comparing the pages both servers return (front page, feeds, REST routes,
login, 404, admin screens, with nonces, times, ids and paths normalised)
shows no difference that comes from the engine: what remains is the
random `antispambot()` encoding of e-mail addresses, the "Opcode cache"
Site Health test (php's OPcache is loaded, nphp has none) and times.

## The console items

`reference/ref.sh console php|nphp` (see [the Laravel
checklist's console items](02-laravel-acceptance.md#the-console-items))
also runs WordPress from the command line, with no web server, on a fresh
copy and a fresh database:

| ID | What must work |
|---|---|
| C02 | WordPress is installed from the command line (`wp_install()` from `wp-admin/includes/upgrade.php`): the site exists and the admin can log in with the password given |
| C01 | `wp-load.php` in a script reads options and schedules a due event, and `wp-cron.php` run from the command line runs it; the output is the same as under php |

Results (2026-12-06, WordPress 7.1.5, PHP 8.5.13): both pass under php
and under nphp, with the same output.

## WordPress's PHPUnit suite

The epic is done when WordPress's own PHPUnit suite (`wordpress-develop`
at the pinned version's tag) has the same results under nphp as under
php on the same machine, apart from documented groups.

```bash
reference/ref.sh start              # MySQL
cargo build --release
tools/run_wordpress_phpunit_suite.sh
```

The first run clones `wordpress-develop` at the tag of `ref.sh`'s
`WP_VERSION` into `corpus/wordpress-develop` and installs its dev
dependencies (PHPUnit 9.6 and the Yoast polyfills) with Composer under
php; both need the network, so it isn't a CI step. Then it writes
`wp-tests-config.php` (the database from the environment; the installer
runs with the engine under test, `PHP_BINARY`) and runs the suite as
WordPress's own CI runs it for a single site: `phpunit.xml.dist`, which
leaves out the groups `ajax`, `ms-files`, `ms-required`, `external-http`
and `html-api-web-platform-tests` (`ajax` runs on its own in WordPress's
CI, the others need multisite or the network). Each engine gets its own
databases (`wordpress_tests_<engine>_<shard>`, created on the reference
MySQL through its socket). `WP_TESTS_SHARDS=4` runs each engine's suite
as four processes at once: each takes a run of the test folders in their
usual order, and its bootstrap first loads what the other folders' test
files load when PHPUnit reads them, as one whole run would. The JUnit
logs are merged and compared test by test by
`tools/compare_phpunit_results.py`; the logs and outputs are in
`target/wordpress_phpunit/`.

### Results (2026-12-06, epic 9: wordpress-develop 7.1.5, PHPUnit 9.6.39, MySQL 8.4, PHP 8.5.13, four shards)

| | tests | pass | failure | error | skipped |
|---|---|---|---|---|---|
| php | 30,832 | 30,785 | 11 | 7 | 29 |
| nphp | 30,815 | 30,734 | 5 | 1 | 75 |

nphp's results are the same as on 2026-12-05. 75 tests have a different
result (72 on 2026-12-05, when a different set of image tests failed
under php's Imagick editor; 130 before SimpleXML, exif, `iptcparse()`, the `mb_ereg*()`
family and the rest of `getimagesize()`); every one has a cause outside
the engine:

- **Imagick, which nphp doesn't have** (the host's php loads it from its
  `php.ini`; the owner deferred it on 2026-12-05, as it means vendoring
  ImageMagick), 67 tests: `Tests_Image_Editor_Imagick`,
  `Test_Image_Resize_Imagick`, the image tests whose data sets list the
  Imagick editor (missing from nphp's log), and the tests that need an
  editor that reads AVIF, HEIC or PDF (`Tests_Image_Functions`' AVIF data
  sets and PDF previews, `Tests_Media::test_heic_image_upload_is_converted_to_jpeg`,
  `Tests_Functions::test_wp_getimagesize_heic`; gd can't, Imagick can).
  Four are the other way round: under php WordPress picks the Imagick
  editor, which makes `Tests_Image_Intermediate_Size`'s
  `test_get_intermediate_sizes_by_array_nearest`, `_zero_height` and
  `test_get_intermediate_size_with_small_size_array` error and
  `Tests_Image_Functions::test_wp_image_editor_should_respect_image_edit_thumbnails_separately_filters`
  fail; nphp uses gd and passes them.
- **The host's PHP, not PHP itself** (php fails, nphp passes), 8 tests:
  Ubuntu's PHP reads the system's time zone database, which leaves out
  the deprecated names (`America/Buenos_Aires`, `EST`) that PHP's bundled
  database, and nphp's, still have (`Tests_Date_*`,
  `Tests_Option_SanitizeOption`, `Tests_Admin_IncludesSchema`,
  `Tests_Functions_wpTimezoneOverrideOffset`).

The xsl tests (`Tests_Sitemaps_wpSitemapsRenderer`) and intl's
`Normalizer` test (`Tests_Formatting_RemoveAccents`) now have the same
results under both engines.

No test is left out any more: `Test_oEmbed_Controller::test_rest_pre_serve_request`,
which ended the whole PHPUnit process while SimpleXML was missing, runs
and passes under both engines.

`Tests_User_CountUserPosts::test_count_user_posts_for_user_created_after_being_assigned_posts`
reads the next user id from `INFORMATION_SCHEMA.TABLES` by table name
only, so its result depends on which other test databases the MySQL
server holds (it passed under both engines here).

Fixed in nphp while comparing (each with a differential test): `getopt()`
(PHPUnit's runner), `A::$$name` static property reads, `"\X41"` hex
escapes, `unserialize()` of plain property names into declared
protected and private properties (PHPUnit's `ExceptionWrapper` between
processes), an exception thrown by an error handler for an argument
check's deprecation, `log_errors` to the `error_log` file, and `copy()`
of a file onto itself. Later: the `http://`, `https://`, `ftp://` and
`ftps://` wrappers, TLS socket streams, and `getimagesize()` of a URL
(`Tests_Functions::test_wp_is_stream`, `::test_wp_normalize_path`,
`Tests_Image_Functions::test_wp_crop_image_with_url`, which reads an
image from `https://s.w.org`).

## Not in the first goal

- Multisite.
- Popular plugins beyond the one installed in W05 (WooCommerce and others
  come after the first goal).
