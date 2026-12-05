// WordPress (W01-W12, dev-docs/03-wordpress-acceptance.md) and the Laravel
// test app (dev-docs/02-laravel-acceptance.md) in Chromium, against a site
// served by php-fpm or nphp fpm behind nginx. reference/ref.sh browser
// php|nphp starts the servers and runs this suite.
//
//   NPHP_BROWSER_WP_URL       WordPress, freshly copied with an empty
//                             database (W01 runs the install wizard)
//   NPHP_BROWSER_LARAVEL_URL  the Laravel test app (reference/laravel-app)
//   NPHP_BROWSER_NETWORK=1    also W05 and W06, which install a plugin and
//                             a theme from wordpress.org
//   NPHP_BROWSER_SPEED_CHECK=0  W11 allows Site Health's one speed issue
//                             ("Page cache is not detected and the server
//                             response time is slow"), for slow machines
//
// A site whose URL isn't set is skipped.

const { defineConfig } = require('@playwright/test');

module.exports = defineConfig({
    testDir: './tests',
    // The WordPress items build on each other (W01 installs the site that
    // the others use): one worker, in order.
    workers: 1,
    fullyParallel: false,
    timeout: 120_000,
    expect: { timeout: 15_000 },
    reporter: [['list']],
    use: {
        browserName: 'chromium',
        headless: true,
        actionTimeout: 20_000,
        navigationTimeout: 60_000,
        trace: 'retain-on-failure',
    },
    projects: [
        {
            name: 'wordpress',
            testMatch: /wordpress\.spec\.js/,
            use: { baseURL: process.env.NPHP_BROWSER_WP_URL },
        },
        {
            name: 'laravel',
            testMatch: /laravel\.spec\.js/,
            use: { baseURL: process.env.NPHP_BROWSER_LARAVEL_URL },
        },
    ],
});
