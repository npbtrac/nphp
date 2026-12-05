// The Laravel test app's acceptance items (dev-docs/02-laravel-acceptance.md)
// that a browser sees: pages, forms, sessions, cookies, CSRF, validation,
// login, uploads and the error page. The rest (Eloquent, migrations,
// cache, queue, mail, the PHPUnit suite) is PHPUnit's, under ref.sh check.

const nodeCrypto = require('node:crypto');
const { test, expect } = require('@playwright/test');

const RUN_TAG = `${Date.now()}`;

test.describe.configure({ mode: 'serial' });
test.skip(!process.env.NPHP_BROWSER_LARAVEL_URL, 'NPHP_BROWSER_LARAVEL_URL is not set');

test('L01 Laravel boots and renders the welcome page', async ({ page: browserPage }) => {
    const welcomeResponse = await browserPage.goto('/');
    expect(welcomeResponse.status()).toBe(200);
    await expect(browserPage).toHaveTitle(/Laravel/);
    await expect(browserPage.locator('body')).toContainText("Let's get started");
});

test('L02 routes: parameters, optional parameters, constraints, 404, 405', async ({
    page: browserPage,
}) => {
    await browserPage.goto('/hello/World');
    await expect(browserPage.locator('body')).toHaveText('Hello, World');
    await browserPage.goto('/greet');
    await expect(browserPage.locator('body')).toHaveText('Hi, guest');
    expect((await browserPage.goto('/hello/123')).status()).toBe(404);
    expect((await browserPage.goto('/no-such-route')).status()).toBe(404);
    expect((await browserPage.request.put('/hello/World')).status()).toBe(405);
    expect((await browserPage.goto('/posts')).status()).toBe(200);
});

test('L03 Blade: escaping, raw HTML, conditions, loops, components', async ({
    page: browserPage,
}) => {
    let isAlertShown = false;
    browserPage.on('dialog', async (shownDialog) => {
        isAlertShown = true;
        await shownDialog.dismiss();
    });
    await browserPage.goto('/blade');
    await expect(browserPage.locator('p.escaped')).toHaveText('<script>alert(1)</script>');
    await expect(browserPage.locator('p.raw strong')).toHaveText('bold');
    await expect(browserPage.locator('body')).toContainText('Flag is on');
    await expect(browserPage.locator('li')).toHaveText(['1. one', '2. two', '3. three (last)']);
    await expect(browserPage.locator('#note')).toContainText('Careful');
    expect(isAlertShown).toBe(false);
});

test('L07 sessions and flash data across requests', async ({ browser: chromiumBrowser }) => {
    const firstContext = await chromiumBrowser.newContext();
    const firstPage = await firstContext.newPage();
    await firstPage.goto('/session/put/apple');
    await firstPage.goto('/session/get');
    await expect(firstPage.locator('body')).toHaveText('apple');
    await firstPage.goto('/session/flash/hi');
    await firstPage.goto('/session/flash-read');
    await expect(firstPage.locator('body')).toHaveText('hi');
    await firstPage.goto('/session/flash-read');
    await expect(firstPage.locator('body')).toHaveText('none');
    const otherContext = await chromiumBrowser.newContext();
    const otherPage = await otherContext.newPage();
    await otherPage.goto('/session/get');
    await expect(otherPage.locator('body')).toHaveText('none');
    await firstContext.close();
    await otherContext.close();
});

test('L08 encrypted cookies', async ({ page: browserPage, context: browserContext }) => {
    await browserPage.goto('/cookie/set');
    const demoCookie = (await browserContext.cookies()).find(
        (storedCookie) => storedCookie.name === 'nphp_demo',
    );
    expect(demoCookie).toBeDefined();
    expect(demoCookie.value).not.toContain('secret-value');
    await browserPage.goto('/cookie/get');
    await expect(browserPage.locator('body')).toHaveText('secret-value');
    await browserContext.addCookies([{ ...demoCookie, value: 'secret-value' }]);
    await browserPage.goto('/cookie/get');
    await expect(browserPage.locator('body')).toHaveText('none');
});

test('L09 CSRF: accepted with the token, 419 without', async ({ page: browserPage }) => {
    await browserPage.goto('/csrf');
    await browserPage.locator('button[type=submit]').click();
    await expect(browserPage.locator('body')).toHaveText('csrf ok');
    // Laravel 13 trusts a same-origin Sec-Fetch-Site without the token, so
    // the forged post comes from another site, with a wrong token.
    const forgedResponse = await browserPage.request.post('/csrf', {
        form: { _token: 'forged' },
        headers: { 'Sec-Fetch-Site': 'cross-site' },
    });
    expect(forgedResponse.status()).toBe(419);
});

test('L10 L11 register with validation errors, dashboard, posts, logout, login', async ({
    page: browserPage,
}) => {
    const userEmail = `browser-${RUN_TAG}@example.com`;
    const userPassword = nodeCrypto.randomBytes(8).toString('hex');
    await browserPage.goto('/register');
    await browserPage.locator('input[name=name]').fill('Browser User');
    await browserPage.locator('input[name=email]').fill(userEmail);
    await browserPage.locator('input[name=password]').fill(userPassword);
    await browserPage.locator('input[name=password_confirmation]').fill(`${userPassword}x`);
    await browserPage.locator('button[type=submit]').click();
    // L10: the error is flashed and shown, the old input kept.
    await expect(browserPage.locator('body')).toContainText('confirmation');
    await expect(browserPage.locator('input[name=email]')).toHaveValue(userEmail);
    await browserPage.locator('input[name=password]').fill(userPassword);
    await browserPage.locator('input[name=password_confirmation]').fill(userPassword);
    await browserPage.locator('button[type=submit]').click();
    await browserPage.goto('/dashboard');
    await expect(browserPage.locator('body')).toContainText('Logged in as Browser User');
    // L10 with a form request: a post that breaks the rules, then a good one.
    await browserPage.goto('/posts/create');
    await browserPage.locator('input[name=title]').fill(`Browser post ${RUN_TAG}`);
    await browserPage.locator('textarea[name=body]').fill('short');
    await browserPage.getByRole('button', { name: 'Save' }).click();
    await expect(browserPage.locator('.field-error')).toBeVisible();
    await expect(browserPage.locator('input[name=title]')).toHaveValue(`Browser post ${RUN_TAG}`);
    await browserPage.locator('textarea[name=body]').fill('A body that is long enough.');
    await browserPage.getByRole('button', { name: 'Save' }).click();
    await expect(browserPage.locator('body')).toContainText('Post created.');
    await expect(browserPage.locator('body')).toContainText(`Browser post ${RUN_TAG}`);
    // L11: log out, the dashboard sends to the login page, log in again.
    await browserPage.locator('nav button[type=submit]', { hasText: 'Log out' }).click();
    await browserPage.goto('/dashboard');
    await expect(browserPage).toHaveURL(/\/login$/);
    await browserPage.locator('input[name=email]').fill(userEmail);
    await browserPage.locator('input[name=password]').fill(userPassword);
    await browserPage.locator('button[type=submit]').click();
    await browserPage.goto('/dashboard');
    await expect(browserPage.locator('body')).toContainText('Logged in as Browser User');
});

test('L12 3 MB upload, downloaded byte for byte', async ({ page: browserPage }) => {
    await browserPage.goto('/csrf');
    const csrfToken = await browserPage.locator('input[name=_token]').inputValue();
    const uploadBytes = nodeCrypto.randomBytes(3 * 1024 * 1024);
    const uploadDigest = nodeCrypto.createHash('sha1').update(uploadBytes).digest('hex');
    const uploadResponse = await browserPage.request.post('/upload', {
        headers: { Accept: 'application/json' },
        multipart: {
            _token: csrfToken,
            file: { name: 'upload.bin', mimeType: 'application/octet-stream', buffer: uploadBytes },
        },
    });
    expect(uploadResponse.status()).toBe(200);
    const uploadResult = await uploadResponse.json();
    expect(uploadResult.sha1).toBe(uploadDigest);
    const downloadResponse = await browserPage.request.get(`/uploads/${uploadResult.name}`);
    expect(downloadResponse.status()).toBe(200);
    const downloadDigest = nodeCrypto
        .createHash('sha1')
        .update(await downloadResponse.body())
        .digest('hex');
    expect(downloadDigest).toBe(uploadDigest);
});

test('L17 500 page in production mode', async ({ page: browserPage }) => {
    const errorResponse = await browserPage.goto(`/boom?id=browser${RUN_TAG}`);
    expect(errorResponse.status()).toBe(500);
    await expect(browserPage.locator('body')).toContainText('Server Error');
    await expect(browserPage.locator('body')).not.toContainText('nphp boom');
});
