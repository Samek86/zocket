// Captures official Rocket.Chat 0.74.3 admin screens (all nav pages,
// settings groups and subpages) against the dev server, Japanese UI.
//   node admin-official.mjs <outdir> [name ...]
// Writes <name>.png (1212x800 web view) per screen; prints route result.
import fs from 'node:fs';
import path from 'node:path';
import { chromium } from 'playwright-core';

const BASE = process.env.ZOCKET_BASE_URL || 'http://127.0.0.1:3000';
const CHROME = process.env.CHROME || (process.platform === 'win32'
  ? 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'
  : '/usr/local/bin/google-chrome');
const out = process.argv[2] || 'admin-official';
const wanted = process.argv.slice(3);

const GROUPS = ['Accounts','Analytics','Assets','AtlassianCrowd','Blockstack','Bots','CAS',
 'CustomSoundsFilesystem','E2E Encryption','Email','EmojiCustomFilesystem','FileUpload','General',
 'IRC_Federation','Layout','LDAP','Livechat','LiveStream & Broadcasting','Logs','Message','Meta',
 'OAuth','OTR','Push','Rate Limiter','RetentionPolicy','SAML','Search','Setup_Wizard','SlackBridge',
 'Smarsh','SMS','UserDataDownload','Video Conference','Webdav Integration','WebRTC'];

const ROUTES = {
  'admin-info': '/admin/info', 'admin-import': '/admin/import', 'admin-rooms': '/admin/rooms',
  'admin-users': '/admin/users', 'admin-permissions': '/admin/permissions',
  'admin-cloud': '/admin/cloud', 'admin-sounds': '/admin/custom-sounds',
  'admin-emoji': '/admin/emoji-custom', 'admin-integrations': '/admin/integrations',
  'admin-logs': '/admin/view-logs', 'admin-mailer': '/admin/mailer',
  'admin-oauth-apps': '/admin/oauth-apps', 'admin-apps': '/admin/apps',
  'admin-role': '/admin/permissions/admin/edit',
  'admin-integration-new': '/admin/integrations/new',
  'admin-integration-history': '/admin/integrations',
  'admin-integration-zapier': '/admin/integrations/additional/zapier',
  'admin-oauth-app': '/admin/oauth-app',
  'admin-cloud-register': '/admin/cloud',
  'admin-cloud-connect': '/admin/cloud',
  'admin-cloud-linked': '/admin/cloud',
  'admin-cloud-login': '/admin/cloud',
  'admin-import-history': '/admin/import/history',
  'admin-import-prepare': '/admin/import',
  'admin-import-progress': '/admin/import',
  ...Object.fromEntries(GROUPS.map((g) => [
    `admin-group-${g.replace(/[^A-Za-z0-9]+/g, '_')}`, `/admin/${encodeURIComponent(encodeURIComponent(g))}`])),
};

// Click-driven screens: [route, selector-or-text]
const CLICKS = {
  'admin-flex-user': ['/admin/users', 'table tbody tr'],
  'admin-flex-room': ['/admin/rooms', 'table tbody tr'],
  'admin-user-add': ['/admin/users', 'text=ユーザーを追加'],
  'admin-emoji-add': ['/admin/emoji-custom', '.rc-button--primary, button'],
  'admin-sound-add': ['/admin/custom-sounds', '.rc-button--primary, button'],
  'admin-app': ['/admin/apps', 'a[href*="/admin/apps/"]'],
};

async function settle(page) {
  await page.waitForTimeout(2600);
  // Admin shell present = left admin nav rendered (not the main sidebar).
  const admin = await page.evaluate(() =>
    !!document.querySelector('.admin-table, .page-settings, .rc-page, .admin-integrations, .page-list, .page-home, .cloud-page, .import-page, .apps-page, .oauth-apps, .page-settings, .settings, .rc-table, table'));
  return admin;
}

const browser = await chromium.launch({ executablePath: CHROME, args: ['--lang=ja'] });
const ctx = await browser.newContext({ viewport: { width: 1212, height: 800 }, locale: 'ja-JP' });
const page = await ctx.newPage();
await page.goto(BASE + '/home');
await page.waitForSelector('#login-card', { timeout: 60000 });
await page.fill('input[name=emailOrUsername]', 'admin');
await page.fill('input[name=pass]', 'adminadmin');
await page.click('button.login', { force: true });
await page.waitForSelector('.sidebar', { timeout: 60000 });
await page.waitForTimeout(2500);
fs.mkdirSync(out, { recursive: true });

const names = wanted.length ? wanted : [...Object.keys(ROUTES), ...Object.keys(CLICKS)];
for (const name of names) {
  try {
    if (ROUTES[name]) {
      await page.goto(BASE + ROUTES[name], { waitUntil: 'domcontentloaded' });
    } else if (CLICKS[name]) {
      await page.goto(BASE + CLICKS[name][0], { waitUntil: 'domcontentloaded' });
      await page.waitForTimeout(2600);
      const el = page.locator(CLICKS[name][1]).first();
      if (await el.count()) await el.click({ force: true }).catch(() => {});
    } else { console.log(`unknown ${name}`); continue; }
    const ok = await settle(page);
    const info = await page.evaluate(() => ({
      url: location.pathname,
      head: (document.querySelector('h1,h2,.rc-page__header-title')?.textContent || '').trim().slice(0, 60),
      text: document.body.innerText.replace(/\s+/g, ' ').slice(0, 160),
    }));
    await page.screenshot({ path: path.join(out, `${name}.png`) });
    console.log(`${name} ok=${ok} url=${info.url} head="${info.head}" text="${info.text}"`);
  } catch (err) {
    console.log(`${name} FAIL ${err.message.split('\n')[0]}`);
  }
}
await browser.close();
