// Captures the official Rocket.Chat 0.74.3 web UI (the client inside desktop
// 2.17.11) against the local dev server, in Japanese, for docs/screens/.
//
//   cd tools/screens && npm install && node official.mjs [screen ...]
//
// Each screen writes docs/screens/<name>/official.png (the 68px Electron server
// strip from 2.17.11 plus the 1212x800 web view = 1280x800) and
// /tmp/zocket-screens/<name>.geometry.txt with element boxes and computed styles.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { chromium } from 'playwright-core';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '../..');
const BASE = process.env.ZOCKET_BASE_URL || 'http://localhost:3000';
const CHROME = process.env.CHROME || (process.platform === 'win32'
  ? 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'
  : '/usr/local/bin/google-chrome');
const STRIP = 68;
const WIDTH = 1280;
const HEIGHT = 800;
const GEOMETRY = process.env.ZOCKET_GEOMETRY_DIR || path.join(os.tmpdir(), 'zocket-screens');

const wait = (page, ms = 800) => page.waitForTimeout(ms);

async function room(page, route) {
  await page.goto(BASE + route);
  await page.waitForSelector('.messages-box .message', { timeout: 30000 }).catch(() => {});
  await wait(page, 2500);
  await page.mouse.move(5, 795);
}

async function action(page, route, id) {
  await room(page, route);
  const button = page.locator(`.rc-room-actions__action[data-id="${id}"] button`);
  if (await button.count()) {
    await button.first().click({ force: true });
  } else {
    await page.evaluate(() => document.querySelector('.rc-room-actions .js-more')?.click());
    await wait(page, 800);
    // The popover items are not Playwright-clickable (zero-height anchors);
    // dispatch the click the way the template handler receives it.
    await page.evaluate((dataId) => {
      const el = document.querySelector(
        `.rc-popover .js-action[data-id="${dataId}"], .rc-popover [data-id="${dataId}"]`);
      if (!el) throw new Error(`no popover action ${dataId}`);
      el.click();
    }, id);
  }
  await wait(page, 1800);
  await page.mouse.move(5, 795);
}

export const SCREENS = {
  login: async (page) => {
    await page.goto(BASE + '/home');
    await page.waitForSelector('#login-card');
    await wait(page, 1500);
  },
  register: async (page) => {
    await page.goto(BASE + '/home');
    await page.waitForSelector('#login-card');
    await page.click('.register', { force: true });
    await wait(page, 1200);
  },
  'forgot-password': async (page) => {
    await page.goto(BASE + '/home');
    await page.waitForSelector('#login-card');
    await page.click('.forgot-password', { force: true });
    await wait(page, 1200);
  },
  home: async (page) => {
    await page.goto(BASE + '/home');
    await wait(page, 2500);
  },
  'room-channel': (page) => room(page, '/channel/zocket'),
  'room-direct': (page) => room(page, '/direct/yamada'),
  'room-group': (page) => room(page, '/group/開発チーム'),
  'room-readonly': (page) => room(page, '/channel/お知らせ'),
  'room-archived': (page) => room(page, '/channel/archive-2025'),
  'sidebar-user-menu': async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.sidebar__header .avatar', { force: true });
    await wait(page);
  },
  'sidebar-view-mode': async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.sidebar__toolbar-button:nth-child(3)', { force: true });
    await wait(page);
  },
  'sidebar-sort': async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.sidebar__toolbar-button:nth-child(4)', { force: true });
    await wait(page);
  },
  'sidebar-options': async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.sidebar__toolbar-button:nth-child(6)', { force: true });
    await wait(page);
  },
  'sidebar-search': async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.sidebar__toolbar-button:nth-child(1)', { force: true });
    await wait(page);
  },
  directory: async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.sidebar__toolbar-button:nth-child(2)', { force: true });
    await wait(page, 2000);
  },
  'create-channel': async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.sidebar__toolbar-button:nth-child(5)', { force: true });
    await wait(page, 1500);
  },
  'header-kebab-channel': async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.rc-room-actions .js-more', { force: true });
    await wait(page);
  },
  'header-kebab-direct': async (page) => {
    await room(page, '/direct/yamada');
    await page.click('.rc-room-actions .js-more', { force: true });
    await wait(page);
  },
  'flex-room-info': (page) => action(page, '/channel/zocket', 'channel-settings'),
  'flex-search': (page) => action(page, '/channel/zocket', 'rocket-search'),
  'flex-members': (page) => action(page, '/channel/zocket', 'members-list'),
  'flex-add-users': (page) => action(page, '/channel/zocket', 'addUsers'),
  'flex-files': (page) => action(page, '/channel/zocket', 'uploaded-files-list'),
  'flex-mentions': (page) => action(page, '/channel/zocket', 'mentions'),
  'flex-starred': (page) => action(page, '/channel/zocket', 'starred-messages'),
  'flex-pinned': (page) => action(page, '/channel/zocket', 'pinned-messages'),
  'flex-shortcuts': (page) => action(page, '/channel/zocket', 'keyboard-shortcut-list'),
  'flex-notifications': (page) => action(page, '/channel/zocket', 'push-notifications'),
  'flex-user-info': (page) => action(page, '/direct/yamada', 'user-info'),
  'flex-otr': (page) => action(page, '/direct/yamada', 'otr'),
  'message-hover': async (page) => {
    await room(page, '/channel/zocket');
    const last = page.locator('.message').last();
    await last.hover({ force: true });
    await wait(page, 500);
  },
  'message-menu': async (page) => {
    await room(page, '/channel/zocket');
    const last = page.locator('.message').last();
    await last.hover({ force: true });
    await wait(page, 300);
    await last.locator('.message-actions__menu').click({ force: true });
    await wait(page);
  },
  'emoji-picker': async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.rc-message-box__icon.emoji-picker-icon', { force: true });
    await wait(page, 1200);
  },
  'composer-actions': async (page) => {
    await room(page, '/channel/zocket');
    await page.click('.rc-message-box__action-menu', { force: true });
    await wait(page);
  },
  'account-preferences': async (page) => {
    await page.goto(BASE + '/account/preferences');
    await wait(page, 2500);
  },
  'account-profile': async (page) => {
    await page.goto(BASE + '/account/profile');
    await wait(page, 2500);
  },
  'account-security': async (page) => {
    await page.goto(BASE + '/account/security');
    await wait(page, 2500);
  },
  'account-tokens': async (page) => {
    await page.goto(BASE + '/account/tokens');
    await wait(page, 2500);
  },
  'admin-info': async (page) => {
    await page.goto(BASE + '/admin/info');
    await wait(page, 3000);
  },
  // Admin list pages and settings groups (0.74.3 admin routes). The group
  // screens take the settings group id: admin-group-General, etc.
  ...Object.fromEntries([
    ['admin-import', '/admin/import'],
    ['admin-rooms', '/admin/rooms'],
    ['admin-users', '/admin/users'],
    ['admin-permissions', '/admin/permissions'],
    ['admin-cloud', '/admin/cloud'],
    ['admin-sounds', '/admin/custom-sounds'],
    ['admin-emoji', '/admin/custom-emoji'],
    ['admin-integrations', '/admin/integrations'],
    ['admin-logs', '/admin/view-logs'],
    ['admin-mailer', '/admin/mailer'],
    ['admin-oauth-apps', '/admin/oauth-apps'],
    ['admin-apps', '/admin/apps'],
  ].map(([name, route]) => [name, async (page) => {
    await page.goto(BASE + route);
    await wait(page, 3000);
  }])),
};

const LOGGED_OUT = new Set(['login', 'register', 'forgot-password']);

async function dump(page) {
  return page.evaluate(() => {
    const out = [];
    const walk = (el, depth) => {
      const r = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      if (r.width > 0 && r.height > 0 && cs.visibility !== 'hidden' && cs.display !== 'none') {
        const own = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent.trim()).join(' ').trim();
        const use = el.tagName.toLowerCase() === 'use' ? ` use=${el.getAttribute('xlink:href')}` : '';
        out.push(`${' '.repeat(depth)}${el.tagName.toLowerCase()}.${(el.getAttribute('class') || '').split(' ')[0]} [${Math.round(r.x)},${Math.round(r.y)} ${Math.round(r.width)}x${Math.round(r.height)}] fs=${cs.fontSize} fw=${cs.fontWeight} c=${cs.color} bg=${cs.backgroundColor} lh=${cs.lineHeight} pad=${cs.padding} br=${cs.borderRadius} bd=${cs.borderTopWidth} ${cs.borderTopColor} sh=${cs.boxShadow === 'none' ? '-' : cs.boxShadow}${use}${own ? ` "${own.slice(0, 60)}"` : ''}`);
      }
      for (const c of el.children) walk(c, depth + 1);
    };
    walk(document.body, 0);
    return out.join('\n');
  });
}

async function strip(browser) {
  const page = await browser.newPage({ viewport: { width: STRIP, height: HEIGHT } });
  await page.goto(`${pathToFileURL(path.join(here, 'electron-strip.html'))}?server=${encodeURIComponent(BASE)}`);
  await wait(page, 800);
  const png = await page.screenshot();
  await page.close();
  return png;
}

async function main() {
  const wanted = process.argv.slice(2);
  const names = wanted.length ? wanted : Object.keys(SCREENS);
  const browser = await chromium.launch({ executablePath: CHROME, args: ['--lang=ja', '--font-render-hinting=none'] });
  const stripPng = await strip(browser);
  fs.mkdirSync(GEOMETRY, { recursive: true });
  fs.writeFileSync(path.join(GEOMETRY, 'strip.png'), stripPng);
  const ctx = await browser.newContext({ viewport: { width: WIDTH - STRIP, height: HEIGHT }, locale: 'ja-JP', deviceScaleFactor: 1 });
  const page = await ctx.newPage();
  let loggedIn = false;
  for (const name of names) {
    const run = SCREENS[name] || (name.startsWith('admin-group-')
      ? async (page) => {
        await page.goto(`${BASE}/admin/settings/${name.slice('admin-group-'.length)}`);
        await wait(page, 3000);
      }
      : undefined);
    if (!run) {
      console.error(`unknown screen ${name}`);
      process.exitCode = 2;
      continue;
    }
    const needLogin = !LOGGED_OUT.has(name);
    if (needLogin && !loggedIn) {
      await page.goto(BASE + '/home');
      await page.waitForSelector('#login-card', { timeout: 60000 });
      await page.fill('input[name=emailOrUsername]', 'admin');
      await page.fill('input[name=pass]', 'adminadmin');
      await page.click('button.login', { force: true });
      await page.waitForSelector('.sidebar', { timeout: 60000 });
      await wait(page, 2500);
      loggedIn = true;
    }
    if (!needLogin && loggedIn) {
      await page.evaluate(() => new Promise((resolve) => Meteor.logout(resolve)));
      await wait(page, 1000);
      loggedIn = false;
    }
    try {
      await run(page);
    } catch (err) {
      console.error(`${name}: ${err.message.split('\n')[0]}`);
      process.exitCode = 1;
      continue;
    }
    const dir = path.join(repo, 'docs/screens', name);
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(path.join(GEOMETRY, `${name}.web.png`), await page.screenshot());
    fs.writeFileSync(path.join(GEOMETRY, `${name}.geometry.txt`), await dump(page));
    console.log(`captured ${name}`);
    await page.keyboard.press('Escape').catch(() => {});
    await page.mouse.click(WIDTH - STRIP - 5, HEIGHT - 5).catch(() => {});
  }
  await browser.close();
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  await main();
}
