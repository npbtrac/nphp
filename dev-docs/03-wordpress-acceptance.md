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
names. **Checked by** says how the item is verified: an HTTP check in
`reference/ref.sh check`, or a manual step in a browser. Items still marked
*planned* have no check yet. WordPress is never modified to make a check
pass: no core patches, no must-use plugins, no special settings.

## The checklist

| ID | Feature | What must work | Checked by |
|---|---|---|---|
| W01 | Install wizard | A fresh WordPress with an empty database: `wp-admin/install.php` creates the site and the admin user, and the front page then returns 200. | `ref.sh check` |
| W02 | Login | Log in through `wp-login.php` and reach the dashboard; a wrong password is rejected; logging out ends the session. | `ref.sh check` (login) |
| W03 | Block editor | The editor page (`post-new.php`) loads. Through the REST API, with a logged-in user's nonce: create a post made of blocks, update it, publish it, and read it back. The post renders on the front end. | planned |
| W04 | Media upload | Upload a JPEG and a PNG through the media library (`async-upload.php`): the files are stored under `wp-content/uploads/`, every registered thumbnail size is generated (with Imagick or GD), and the attachment appears in the REST API. | planned |
| W05 | Plugins from wordpress.org | Search, install and activate a plugin from the WordPress.org directory through the admin (for example Classic Editor), then deactivate and delete it. Needs internet access. | planned |
| W06 | Themes from wordpress.org | Install and activate a theme from the WordPress.org directory, then switch back to the default theme. Needs internet access. | planned |
| W07 | Permalinks | Switch to "Post name" permalinks: pretty URLs for posts, pages, categories and the REST API (`/wp-json/`) return 200, and unknown URLs return the theme's 404 page. | planned |
| W08 | Comments | A visitor submits a comment on a post; it is held for moderation, the admin approves it, and it is shown on the post. | planned |
| W09 | Search | `/?s=word` lists the matching posts and only those. | planned |
| W10 | WP-Cron | A scheduled event is run by a request to `wp-cron.php`, and is removed from the schedule afterwards. | planned |
| W11 | Site Health | *Tools → Site Health* shows no "critical" issues, and its REST tests (`/wp-json/wp-site-health/v1/tests/...`) succeed. | planned |
| W12 | Front end | The front page, a single post, a page, a category archive and the RSS feed (`/feed/`) return 200 with the expected content. | planned |

## Not in the first goal

- Multisite.
- Running WordPress's own PHPUnit suite (that is part of roadmap step 5).
- Popular plugins beyond the one installed in W05 (WooCommerce and others
  come after the first goal).
