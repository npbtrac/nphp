// WordPress's acceptance items W01-W12 (dev-docs/03-wordpress-acceptance.md)
// in a real browser: the pages, forms and admin JavaScript a user goes
// through. The site must be a fresh copy with an empty database.

const nodeCrypto = require('node:crypto');
const { test, expect } = require('@playwright/test');

const ADMIN_USER = 'admin';
const ADMIN_PASSWORD = `Nphp-${nodeCrypto.randomBytes(12).toString('hex')}!`;
const SITE_TITLE = 'nphp browser';
const RUN_TAG = `${Date.now()}`;
const IS_NETWORK_ALLOWED = process.env.NPHP_BROWSER_NETWORK === '1';
// Site Health's page-cache check fails when the median response time is
// over 600 ms, which measures the machine as much as the engine. CI's
// runners are slower than a developer machine, so CI sets this to 0: W11
// then still fails on any other critical issue, and only notes that one.
const IS_SPEED_CHECKED = process.env.NPHP_BROWSER_SPEED_CHECK !== '0';
const SLOW_RESPONSE_TITLE = 'Page cache is not detected and the server response time is slow';

test.describe.configure({ mode: 'serial' });
test.skip(!process.env.NPHP_BROWSER_WP_URL, 'NPHP_BROWSER_WP_URL is not set');

/** The admin's page, logged in from W02 on. */
let adminPage;
/** The block post made in W03, which the later items read. */
let blockPost;
/** W10's post, scheduled a minute ahead at the start. */
let futurePost;

test.beforeAll(async ({ browser: chromiumBrowser }) => {
    const adminContext = await chromiumBrowser.newContext({
        baseURL: process.env.NPHP_BROWSER_WP_URL,
    });
    adminPage = await adminContext.newPage();
});

test.afterAll(async () => {
    await adminPage?.context().close();
});

/** Logs in through wp-login.php. */
async function submitLogin(loginPage, userPassword) {
    await loginPage.goto('/wp-login.php');
    await loginPage.locator('#user_login').fill(ADMIN_USER);
    await loginPage.locator('#user_pass').fill(userPassword);
    await loginPage.locator('#wp-submit').click();
}

/** A REST API request from an admin page, with its nonce (wp.apiFetch). */
async function callRestApi(requestPath, requestMethod = 'GET', requestBody = undefined) {
    if (!(await adminPage.evaluate(() => typeof window.wp?.apiFetch === 'function'))) {
        await adminPage.goto('/wp-admin/post-new.php');
        await adminPage.waitForFunction(() => typeof window.wp?.apiFetch === 'function');
    }
    return adminPage.evaluate(
        ([apiPath, apiMethod, apiBody]) =>
            window.wp.apiFetch({ path: apiPath, method: apiMethod, data: apiBody }),
        [requestPath, requestMethod, requestBody],
    );
}

/** A 1600x1200 image drawn in the page's canvas, as a file to upload. */
async function drawTestImage(drawingPage, mimeType) {
    const encodedImage = await drawingPage.evaluate((imageType) => {
        const imageCanvas = document.createElement('canvas');
        imageCanvas.width = 1600;
        imageCanvas.height = 1200;
        const drawContext = imageCanvas.getContext('2d');
        const colorGradient = drawContext.createLinearGradient(0, 0, 1600, 1200);
        colorGradient.addColorStop(0, '#1d4ed8');
        colorGradient.addColorStop(1, '#f59e0b');
        drawContext.fillStyle = colorGradient;
        drawContext.fillRect(0, 0, 1600, 1200);
        drawContext.fillStyle = '#ffffff';
        drawContext.font = '120px sans-serif';
        drawContext.fillText('nphp', 600, 640);
        return imageCanvas.toDataURL(imageType, 0.9).split(',')[1];
    }, mimeType);
    return Buffer.from(encodedImage, 'base64');
}

test('W01 install wizard, then the front page', async () => {
    await adminPage.goto('/wp-admin/install.php');
    // The language screen comes first when translations are available.
    if (await adminPage.locator('#language-continue').isVisible()) {
        await adminPage.locator('#language-continue').click();
    }
    await adminPage.locator('#weblog_title').fill(SITE_TITLE);
    await adminPage.locator('#user_login').fill(ADMIN_USER);
    await adminPage.locator('#pass1').fill(ADMIN_PASSWORD);
    if (await adminPage.locator('.pw-weak').isVisible()) {
        await adminPage.locator('.pw-checkbox').check();
    }
    await adminPage.locator('#admin_email').fill('admin@example.com');
    await adminPage.locator('#submit').click();
    await expect(adminPage.locator('h1')).toHaveText('Success!');
    const frontResponse = await adminPage.goto('/');
    expect(frontResponse.status()).toBe(200);
    await expect(adminPage).toHaveTitle(new RegExp(SITE_TITLE));
});

test('W02 login, dashboard, wrong password rejected, logout', async () => {
    await submitLogin(adminPage, `wrong-${ADMIN_PASSWORD}`);
    await expect(adminPage.locator('#login_error')).toBeVisible();
    await submitLogin(adminPage, ADMIN_PASSWORD);
    await expect(adminPage.locator('h1', { hasText: 'Dashboard' })).toBeVisible();
    const logoutUrl = await adminPage
        .locator('#wp-admin-bar-logout a')
        .getAttribute('href');
    await adminPage.goto(logoutUrl);
    await expect(adminPage.locator('#login-message, .notice-info, .message').first()).toContainText(
        'logged out',
    );
    await adminPage.goto('/wp-admin/');
    await expect(adminPage).toHaveURL(/wp-login\.php/);
    await submitLogin(adminPage, ADMIN_PASSWORD);
    await expect(adminPage.locator('h1', { hasText: 'Dashboard' })).toBeVisible();
    // W10 needs a minute: its post is scheduled now and checked last.
    const dueDate = new Date(Date.now() + 65_000).toISOString().slice(0, 19);
    futurePost = await callRestApi('/wp/v2/posts', 'POST', {
        title: `nphp future ${RUN_TAG}`,
        status: 'publish',
        date_gmt: dueDate,
        content: 'Later.',
    });
    expect(futurePost.status).toBe('future');
});

test('W03 block editor: the editor loads, a block post is saved and published', async () => {
    await adminPage.goto('/wp-admin/post-new.php');
    await adminPage.waitForFunction(() => window.wp?.data?.select('core/editor') !== undefined);
    await expect(
        adminPage.locator('.editor-header, .edit-post-header, .interface-interface-skeleton').first(),
    ).toBeVisible();
    const blockMarkup = `<!-- wp:paragraph -->\n<p>zebra${RUN_TAG} in a paragraph block</p>\n<!-- /wp:paragraph -->`;
    const draftPost = await callRestApi('/wp/v2/posts', 'POST', {
        title: `nphp check ${RUN_TAG}`,
        status: 'draft',
        content: blockMarkup,
    });
    expect(draftPost.status).toBe('draft');
    blockPost = await callRestApi(`/wp/v2/posts/${draftPost.id}`, 'POST', { status: 'publish' });
    expect(blockPost.status).toBe('publish');
    const editedPost = await callRestApi(`/wp/v2/posts/${draftPost.id}?context=edit`);
    expect(editedPost.content.raw).toBe(blockMarkup);
    // The editor opens the saved post with its paragraph block.
    await adminPage.goto(`/wp-admin/post.php?post=${draftPost.id}&action=edit`);
    await adminPage.waitForFunction(
        (wantedText) =>
            window.wp?.data
                ?.select('core/block-editor')
                ?.getBlocks()
                ?.some((editorBlock) => editorBlock.attributes?.content?.toString().includes(wantedText)),
        `zebra${RUN_TAG}`,
    );
    const postResponse = await adminPage.goto(blockPost.link);
    expect(postResponse.status()).toBe(200);
    await expect(adminPage.locator('body')).toContainText(`zebra${RUN_TAG}`);
});

test('W04 media upload: every size WordPress makes', async () => {
    await adminPage.goto('/wp-admin/media-new.php');
    const uploadInput = adminPage.locator('#plupload-upload-ui input[type=file], input[type=file]').first();
    await expect(uploadInput).toBeAttached();
    const expectedWidthMap = {
        thumbnail: 150,
        medium: 300,
        medium_large: 768,
        large: 1024,
        '1536x1536': 1536,
    };
    for (const [mimeType, fileExtension] of [
        ['image/jpeg', 'jpg'],
        ['image/png', 'png'],
    ]) {
        const fileName = `nphp-${fileExtension}-${RUN_TAG}.${fileExtension}`;
        await uploadInput.setInputFiles({
            name: fileName,
            mimeType,
            buffer: await drawTestImage(adminPage, mimeType),
        });
        await expect(
            adminPage.locator('.media-item', { hasText: `nphp-${fileExtension}-${RUN_TAG}` }).locator('.edit-attachment, a[href*="post.php"]').first(),
        ).toBeVisible({ timeout: 60_000 });
        const mediaItems = await callRestApi(
            `/wp/v2/media?search=nphp-${fileExtension}-${RUN_TAG}&context=edit`,
        );
        expect(mediaItems.length).toBe(1);
        const sizeMap = mediaItems[0].media_details.sizes;
        for (const [sizeName, expectedWidth] of Object.entries(expectedWidthMap)) {
            expect(sizeMap[sizeName], `${fileExtension} ${sizeName}`).toBeDefined();
            expect(sizeMap[sizeName].width).toBe(expectedWidth);
            const sizeResponse = await adminPage.request.get(sizeMap[sizeName].source_url);
            expect(sizeResponse.status(), sizeMap[sizeName].source_url).toBe(200);
        }
    }
});

test('W05 plugin from wordpress.org: search, install, activate, deactivate, delete', async () => {
    test.skip(!IS_NETWORK_ALLOWED, 'NPHP_BROWSER_NETWORK=1 reaches wordpress.org');
    await adminPage.goto('/wp-admin/plugin-install.php?s=classic+editor&tab=search&type=term');
    const installButton = adminPage.locator('a.install-now[data-slug="classic-editor"]');
    await installButton.click();
    const activateButton = adminPage.locator('a.activate-now[data-slug="classic-editor"]');
    await expect(activateButton).toBeVisible({ timeout: 90_000 });
    await activateButton.click();
    await expect(adminPage.locator('#message, .notice-success').first()).toContainText('activated');
    await adminPage.locator('#deactivate-classic-editor').click();
    await expect(adminPage.locator('#message, .notice-success').first()).toContainText('deactivated');
    adminPage.once('dialog', (confirmDialog) => confirmDialog.accept());
    await adminPage.locator('#delete-classic-editor').click();
    await expect(adminPage.locator('tr[data-slug="classic-editor"]')).toHaveCount(0, { timeout: 60_000 });
});

test('W06 theme from wordpress.org: install, activate, switch back, delete', async () => {
    test.skip(!IS_NETWORK_ALLOWED, 'NPHP_BROWSER_NETWORK=1 reaches wordpress.org');
    const activeItems = await callRestApi('/wp/v2/themes?status=active');
    const defaultTheme = activeItems[0].stylesheet;
    await adminPage.goto('/wp-admin/theme-install.php');
    await adminPage.waitForFunction(() => typeof window.wp?.updates?.installTheme === 'function');
    await adminPage.evaluate(
        () =>
            new Promise((resolveInstall, rejectInstall) => {
                window.wp.updates
                    .installTheme({ slug: 'twentytwenty' })
                    .done(resolveInstall)
                    .fail(rejectInstall);
            }),
    );
    await adminPage.goto('/wp-admin/themes.php');
    const activateLink = await adminPage
        .locator('.theme[data-slug="twentytwenty"] a.activate')
        .getAttribute('href');
    await adminPage.goto(activateLink);
    expect((await callRestApi('/wp/v2/themes?status=active'))[0].stylesheet).toBe('twentytwenty');
    await adminPage.goto('/wp-admin/themes.php');
    const switchLink = await adminPage
        .locator(`.theme[data-slug="${defaultTheme}"] a.activate`)
        .getAttribute('href');
    await adminPage.goto(switchLink);
    expect((await callRestApi('/wp/v2/themes?status=active'))[0].stylesheet).toBe(defaultTheme);
    await adminPage.goto('/wp-admin/themes.php');
    await adminPage.waitForFunction(() => typeof window.wp?.updates?.deleteTheme === 'function');
    await adminPage.evaluate(
        () =>
            new Promise((resolveDelete, rejectDelete) => {
                window.wp.updates
                    .deleteTheme({ slug: 'twentytwenty' })
                    .done(resolveDelete)
                    .fail(rejectDelete);
            }),
    );
});

test('W07 post-name permalinks: posts, pages, categories, REST, 404', async () => {
    await adminPage.goto('/wp-admin/options-permalink.php');
    await adminPage.locator('#permalink-input-post-name').check();
    await adminPage.locator('#submit').click();
    await expect(adminPage.locator('#setting-error-settings_updated, .notice-success').first()).toBeVisible();
    const newPage = await callRestApi('/wp/v2/pages', 'POST', {
        title: `nphp page ${RUN_TAG}`,
        status: 'publish',
        content: 'A page.',
    });
    const baseUrl = process.env.NPHP_BROWSER_WP_URL.replace(/\/$/, '');
    expect(newPage.link).toBe(`${baseUrl}/nphp-page-${RUN_TAG}/`);
    blockPost = await callRestApi(`/wp/v2/posts/${blockPost.id}`);
    expect(blockPost.link).toBe(`${baseUrl}/nphp-check-${RUN_TAG}/`);
    for (const [pageUrl, wantedText] of [
        [blockPost.link, `zebra${RUN_TAG}`],
        [newPage.link, `nphp page ${RUN_TAG}`],
        [`${baseUrl}/category/uncategorized/`, `nphp check ${RUN_TAG}`],
    ]) {
        const pageResponse = await adminPage.goto(pageUrl);
        expect(pageResponse.status(), pageUrl).toBe(200);
        await expect(adminPage.locator('body')).toContainText(wantedText);
    }
    const restResponse = await adminPage.request.get(`${baseUrl}/wp-json/`);
    expect(restResponse.status()).toBe(200);
    expect((await restResponse.json()).namespaces).toContain('wp/v2');
    const missingResponse = await adminPage.goto(`${baseUrl}/no-such-page-${RUN_TAG}/`);
    expect(missingResponse.status()).toBe(404);
    await expect(adminPage.locator('body')).toContainText(SITE_TITLE);
});

test('W08 comment held for moderation, approved, then shown', async ({ browser: chromiumBrowser }) => {
    const commentText = `Nice post ${RUN_TAG}`;
    const visitorContext = await chromiumBrowser.newContext();
    const visitorPage = await visitorContext.newPage();
    await visitorPage.goto(blockPost.link);
    await visitorPage.locator('#comment').fill(commentText);
    await visitorPage.locator('#author').fill(`Visitor ${RUN_TAG}`);
    await visitorPage.locator('#email').fill(`visitor${RUN_TAG}@example.com`);
    await visitorPage.locator('#commentform [type=submit]').click();
    await expect(visitorPage.locator('body')).toContainText('awaiting moderation');
    await visitorContext.close();
    const otherContext = await chromiumBrowser.newContext();
    const otherPage = await otherContext.newPage();
    await otherPage.goto(blockPost.link);
    await expect(otherPage.locator('body')).not.toContainText(commentText);
    await adminPage.goto('/wp-admin/edit-comments.php?comment_status=moderated');
    const approveLink = await adminPage
        .locator('tr', { hasText: commentText })
        .locator('.approve a')
        .getAttribute('href');
    await adminPage.goto(new URL(approveLink, adminPage.url()).toString());
    await otherPage.goto(blockPost.link);
    await expect(otherPage.locator('body')).toContainText(commentText);
    await otherContext.close();
});

test('W09 search finds the matching post only', async () => {
    await callRestApi('/wp/v2/posts', 'POST', {
        title: `nphp other ${RUN_TAG}`,
        status: 'publish',
        content: 'Nothing to find.',
    });
    const searchResponse = await adminPage.goto(`/?s=zebra${RUN_TAG}`);
    expect(searchResponse.status()).toBe(200);
    await expect(adminPage.locator('body')).toContainText(`nphp check ${RUN_TAG}`);
    const feedResponse = await adminPage.request.get(`/?s=zebra${RUN_TAG}&feed=rss2`);
    const feedText = await feedResponse.text();
    expect(feedText.match(/<item>/g)?.length).toBe(1);
    expect(feedText).toContain(`<title>nphp check ${RUN_TAG}</title>`);
});

test('W11 Site Health: no critical issues', async () => {
    await adminPage.goto('/wp-admin/site-health.php');
    // The page's JavaScript runs the REST tests, then shows the counts.
    await expect(adminPage.locator('.site-health-progress-wrapper')).not.toHaveClass(/loading/, {
        timeout: 90_000,
    });
    const criticalCount = await adminPage
        .locator('#health-check-issues-critical .issue-count')
        .textContent();
    const criticalTitles = await adminPage
        .locator('#health-check-site-status-critical .health-check-accordion-trigger .title')
        .allTextContents();
    if (IS_SPEED_CHECKED) {
        expect(criticalCount, criticalTitles.join(', ')).toBe('0');
        return;
    }
    const otherCriticalTitles = criticalTitles.filter(
        (criticalTitle) => criticalTitle.trim() !== SLOW_RESPONSE_TITLE,
    );
    if (otherCriticalTitles.length !== criticalTitles.length) {
        test.info().annotations.push({
            type: 'note',
            description: `not checked (NPHP_BROWSER_SPEED_CHECK=0): ${SLOW_RESPONSE_TITLE}`,
        });
    }
    expect(otherCriticalTitles, otherCriticalTitles.join(', ')).toEqual([]);
});

test('W12 front page, post, page, category archive and RSS feed', async () => {
    const frontResponse = await adminPage.goto('/');
    expect(frontResponse.status()).toBe(200);
    await expect(adminPage.locator('body')).toContainText(`nphp check ${RUN_TAG}`);
    await adminPage.goto(blockPost.link);
    await expect(adminPage.locator('h1, .wp-block-post-title').first()).toContainText(
        `nphp check ${RUN_TAG}`,
    );
    await adminPage.goto(`/nphp-page-${RUN_TAG}/`);
    await expect(adminPage.locator('body')).toContainText('A page.');
    await adminPage.goto('/category/uncategorized/');
    await expect(adminPage.locator('body')).toContainText(`nphp check ${RUN_TAG}`);
    const feedResponse = await adminPage.request.get('/feed/');
    expect(feedResponse.status()).toBe(200);
    expect(feedResponse.headers()['content-type']).toBe('application/rss+xml; charset=UTF-8');
    expect(await feedResponse.text()).toContain(`nphp check ${RUN_TAG}`);
});

test('W10 WP-Cron publishes a scheduled post', async () => {
    const dueTime = Date.parse(`${futurePost.date_gmt}Z`);
    const waitTime = dueTime - Date.now() + 1_000;
    if (waitTime > 0) {
        await adminPage.waitForTimeout(waitTime);
    }
    let postStatus = 'future';
    for (let tryNumber = 0; tryNumber < 15 && postStatus !== 'publish'; tryNumber += 1) {
        // A visit runs WP-Cron when something is due, as for any visitor.
        await adminPage.request.get(`/wp-cron.php?doing_wp_cron=${Date.now() / 1000}`);
        postStatus = (await callRestApi(`/wp/v2/posts/${futurePost.id}?context=edit`)).status;
        if (postStatus !== 'publish') {
            await adminPage.waitForTimeout(1_000);
        }
    }
    expect(postStatus).toBe('publish');
});
