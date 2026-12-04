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
W06 need wordpress.org and are skipped (`WP_SKIP_ITEMS` sets the list).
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
| W02 login | PASS | PASS |
| W03 block editor | PASS | PASS |
| W04 media upload | PASS | PASS, and the same sizes and metadata as php |
| W05-W06 | skipped (wordpress.org) | skipped |
| W07 permalinks | PASS | PASS |
| W08 comments | PASS | PASS |
| W09 search | PASS | PASS |
| W10 WP-Cron | PASS | PASS |
| W11 Site Health | PASS | FAIL: `page-cache` |
| W12 front end | PASS | PASS |

W04 under both engines makes the same five sizes of each upload
(`thumbnail` 150x150, `medium` 300x225, `medium_large` 768x576, `large`
1024x768, `1536x1536` 1536x1152) with the same file names and metadata.
The PNG files are byte for byte the same. The JPEG files differ in gd's
comment, which names the libjpeg API version (php's Ubuntu libjpeg-turbo
says v80, nphp's v62, as Debian's PHP does), and the `medium` size's pixels
differ slightly: Ubuntu's PHP links the system libgd 2.3.3, whose
`imagecopyresampled()` computes in `float`, where the libgd PHP bundles
(which nphp builds, as the official PHP builds do) computes in `double`.

W11's `php_extensions` test passes under both engines now that nphp has
gd. Its `page-cache` test is critical under nphp only: it
times three requests for the front page and wants their median under
600 ms; nphp takes about 1.1 s (php -S about 0.04 s), most of it
compiling WordPress's ~500 files again on every request (nphp keeps no
compiled code between requests yet).

Comparing the pages both servers return (front page, feeds, REST routes,
login, 404, admin screens, with nonces, times, ids and paths normalised)
shows no difference that comes from the engine: what remains is the
random `antispambot()` encoding of e-mail addresses, the "Opcode cache"
Site Health test (php's OPcache is loaded, nphp has none) and times.

## Not in the first goal

- Multisite.
- Running WordPress's own PHPUnit suite (that is part of roadmap step 5).
- Popular plugins beyond the one installed in W05 (WooCommerce and others
  come after the first goal).
