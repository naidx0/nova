/**
 * THE BUILT SITE, DRIVEN. Chrome opens the dist/ that `npm run build` left, served the way Pages serves
 * it, and does what a visitor does: reads the landing's story, follows every link, installs from
 * /install, opens an invite, and visits an address the old site had.
 *
 * What it reads: dist/ (so a stale build proves nothing about the source; the gate builds first), in
 * headless Chrome through playwright-core. It measures the DOM and layout boxes, not how the page looks.
 * Without Chrome it skips and says why; without dist/ it fails.
 */
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test, { after, before } from 'node:test';
import { DIST, chromePath, load, serve, shouts } from './support.mjs';

const EXE = chromePath();
const skip = EXE ? false : 'no Chrome found: set SEQ_CHROME to a Chrome or Chromium binary';
const { TOOLS } = await load('@/landing/works-with');
const CODE = '7ZK4M2Q9XT3HB6NP';

/*
 * The download contract, rewritten when Nova 0.2 shipped on naidx0/nova: the website takes a visitor to the
 * GitHub release and the one-click installs. So /install, and only /install, prints the commands and links the downloads; every other page
 * sends a visitor there.
 */
const REPO = 'https://github.com/naidx0/nova';
const COMMANDS = {
  mac: 'curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh',
  win: 'irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex',
};
const ZIPS = {
  mac: 'https://github.com/naidx0/nova/releases/latest/download/Nova-aarch64-apple-darwin.zip',
  win: 'https://github.com/naidx0/nova/releases/latest/download/Nova-x86_64-pc-windows-msvc.zip',
};
const LINKS = { repo: REPO, notes: `${REPO}/releases/latest`, guide: `${REPO}/blob/main/docs/INSTALL.md` };
const UA = {
  mac: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
  win: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
  phone: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1',
};

let browser;
let site;
before(async () => {
  if (skip) return;
  assert.ok(fs.existsSync(path.join(DIST, 'index.html')), 'dist/ is missing: run npm run build first');
  const { chromium } = await import('playwright-core');
  browser = await chromium.launch({ executablePath: EXE, headless: true });
  site = await serve(DIST);
});
after(async () => {
  await browser?.close();
  await site?.close();
});

/** Opens `route` and collects what went wrong while it was open. A browser refusing the app link is not the page's fault. */
async function open(route, { width = 1280, height = 800, reducedMotion = 'reduce', colorScheme = 'light', hasTouch = false, userAgent, permissions } = {}) {
  const ctx = await browser.newContext({ viewport: { width, height }, reducedMotion, colorScheme, hasTouch, ...(userAgent ? { userAgent } : {}), ...(permissions ? { permissions } : {}) });
  const page = await ctx.newPage();
  // Capture the actual handoff before Chrome can launch an installed app or redact the URL in its error.
  if (route.startsWith('/join')) {
    await page.addInitScript(() => {
      window.inviteAttempts = [];
      document.addEventListener('click', (event) => {
        const link = event.target.closest('a');
        if (link?.protocol === 'sequence:') {
          event.preventDefault();
          window.inviteAttempts.push(link.href);
        }
      }, true);
    });
  }
  const problems = [];
  const requests = [];
  page.on('console', (m) => {
    if (m.type() === 'error') problems.push(`console: ${m.text()}`);
  });
  page.on('pageerror', (e) => problems.push(`error: ${e}`));
  page.on('requestfailed', (r) => {
    if (!r.url().startsWith('sequence://')) problems.push(`failed: ${r.url()}`);
  });
  page.on('response', (r) => {
    if (r.status() >= 400) problems.push(`${r.status()}: ${r.url()}`);
  });
  page.on('request', (r) => requests.push(r.url()));
  await page.goto(site.origin + route, { waitUntil: 'networkidle' });
  return { page, problems, requests, close: () => ctx.close() };
}

test('the landing loads clean, from this origin only', { skip }, async () => {
  const { page, problems, requests, close } = await open('/');
  try {
    await page.evaluate(async () => {
      // Read the whole page once, so everything that loads late has loaded.
      for (let y = 0; y < document.documentElement.scrollHeight; y += 600) {
        window.scrollTo(0, y);
        await new Promise((r) => setTimeout(r, 40));
      }
    });
    await page.waitForLoadState('networkidle');
    assert.deepEqual(problems, []);
    assert.ok(requests.length > 5);
    assert.ok(!requests.some(url => url.includes('/sky-')));
    for (const r of requests) assert.ok(r.startsWith(site.origin) || r.startsWith('data:') || r.startsWith('blob:'), `loaded from another origin: ${r}`);
    assert.equal(await page.title(), 'Nova — One workspace for your coding agents');
    assert.equal(await page.locator('h1').count(), 1, 'one h1');
  } finally {
    await close();
  }
});

test('nothing gives the page a sideways scroll, from a small phone to a desktop', { skip }, async () => {
  for (const width of [320, 390, 768, 1024, 1440]) {
    for (const route of ['/', '/install', `/join#${CODE}`]) {
      const { page, close } = await open(route, { width, height: 800 });
      try {
        const over = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
        assert.ok(over <= 0, `${route} at ${width}: ${over}px wider than the window`);
      } finally {
        await close();
      }
    }
  }
});

/** What sticks out past the right edge of the window, or sits in a box that scrolls sideways. */
const sideways = (page) =>
  page.evaluate(() => {
    const out = [];
    for (const el of document.querySelectorAll('main *, footer *')) {
      const r = el.getBoundingClientRect();
      const style = getComputedStyle(el);
      if (r.width > 0 && r.right > window.innerWidth + 1 && style.opacity !== '0') out.push(`cut off: ${el.tagName.toLowerCase()}.${String(el.className.baseVal ?? el.className).split(" ")[0]}`);
      if (el.scrollWidth > el.clientWidth + 1 && /auto|scroll/.test(style.overflowX)) out.push(`scrolls sideways: ${el.tagName.toLowerCase()}.${String(el.className).split(" ")[0]}`);
    }
    return [...new Set(out)];
  });

test('every link goes somewhere: a chapter that exists, a page that answers, or a known outside address', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    const links = await page.locator('a[href]').evaluateAll((as) => as.map((a) => a.getAttribute('href')));
    assert.ok(links.length >= 10, `the page has ${links.length} links`);
    const pages = new Set();
    const outside = new Set();
    for (const href of new Set(links)) {
      if (href.startsWith('#')) assert.equal(await page.locator(`[id="${href.slice(1)}"]`).count(), 1, `${href} has no target`);
      else if (href.startsWith('/')) pages.add(href);
      else outside.add(href);
    }
    // The free and open source statement links directly to Nova's license.
    assert.deepEqual(outside, new Set([REPO, REPO + '/blob/main/LICENSE']));
    assert.ok(pages.has('/install') && pages.has('/join'), 'the landing links to both small pages');
    for (const p of pages) {
      const res = await fetch(site.origin + p, { redirect: 'manual' });
      assert.equal(res.status, 200, `${p} answers ${res.status}`);
    }
    // A button with nothing behind it is a dead end: every button is enabled or says why it is not.
    const dead = await page.locator('button:disabled').evaluateAll((bs) => bs.map((b) => b.className));
    assert.deepEqual(dead, [], 'nothing on the page is switched off');
  } finally {
    await close();
  }
});

/** What is wrong with /install as it stands for `os`: the command, the .zip and the three GitHub links against the exact addresses. */
async function installFaults(page, os) {
  const faults = [];
  const command = (await page.textContent('#command')).trim();
  if (command !== COMMANDS[os]) faults.push(`${os} command: ${command}`);
  const zip = await page.getAttribute('#zip', 'href');
  if (zip !== ZIPS[os]) faults.push(`${os} zip: ${zip}`);
  for (const [id, want] of Object.entries(LINKS)) {
    const href = await page.getAttribute(`#${id}`, 'href');
    if (href !== want) faults.push(`${id}: ${href}`);
  }
  for (const href of await page.locator('a[href^="http"]').evaluateAll((as) => as.map((a) => a.href))) {
    if (!(href === REPO || href.startsWith(`${REPO}/`))) faults.push(`not on naidx0/nova: ${href}`);
  }
  return faults;
}

test('no page shouts, and only /install prints a command or links a download', { skip }, async () => {
  assert.deepEqual(shouts('Good company.\nIt works!\nPlain words.'), ['It works!'], 'the check does catch a shout');
  const DOWNLOADS = 'a[download], a[href$=".dmg"], a[href$=".exe"], a[href$=".msi"], a[href$=".zip"], a[href$=".AppImage"], a[href$=".deb"], a[href*="/releases"]';
  for (const route of ['/', '/install', `/join#${CODE}`, '/join#nope']) {
    const { page, close } = await open(route);
    try {
      if (route.startsWith('/join#7')) await page.waitForSelector('#missing', { timeout: 6000 });
      const text = await page.evaluate(() => document.body.innerText);
      assert.ok(text.length > 60, `${route} has words on it`);
      assert.deepEqual(shouts(text), [], `${route} shouts`);
      if (route === '/install') continue;
      assert.equal(await page.locator(DOWNLOADS).count(), 0, `${route} links a download: it should send people to /install`);
      assert.doesNotMatch(text, /curl |\| sh|irm |brew install/, `${route} prints an install command: it should send people to /install`);
    } finally {
      await close();
    }
  }
});

test('/install: this computer first, the other one tap away, each with its exact command, its .zip and the links to naidx0/nova', { skip }, async () => {
  for (const [ua, first] of [['mac', 'mac'], ['win', 'win']]) {
    const { page, problems, close } = await open('/install', { userAgent: UA[ua] });
    try {
      assert.equal(await page.title(), 'Get Nova');
      const tabs = page.locator('[data-install] [role="tab"]');
      assert.deepEqual(await tabs.evaluateAll((ts) => ts.map((t) => t.dataset.os)), first === 'win' ? ['win', 'mac'] : ['mac', 'win'], `${ua} is listed first`);
      assert.equal(await page.getAttribute('[role="tab"][aria-selected="true"]', 'data-os'), first, `${ua} is chosen on arrival`);
      assert.equal(await page.locator('#elsewhere').count(), 0, 'a computer that runs Nova is not told where it runs');
      for (const os of ['mac', 'win']) {
        await page.click(`[role="tab"][data-os="${os}"]`);
        assert.deepEqual(await installFaults(page, os), [], os);
        assert.match(await page.textContent('#needs'), os === 'mac' ? /Apple silicon/ : /Windows 10 or 11, x64/);
        assert.match(await page.textContent('#shell'), os === 'mac' ? /Terminal/ : /PowerShell/);
      }
      assert.match(await page.innerText('.get-zip'), /first open asks once/);
      assert.equal(await page.locator('#repo .gh-mark').count(), 1, 'GitHub is shown by its mark');
      assert.deepEqual(problems, []);
    } finally {
      await close();
    }
  }
});

test('/install: the check catches a wrong address', { skip }, async () => {
  const { page, close } = await open('/install', { userAgent: UA.mac });
  try {
    assert.deepEqual(await installFaults(page, 'mac'), []);
    // Plant a command from the wrong repository, a .zip for the wrong computer, and a link off naidx0/nova.
    await page.evaluate(() => {
      document.querySelector('#command').textContent = 'curl -fsSL https://github.com/naidx0/codeforge/releases/latest/download/install.sh | sh';
      document.querySelector('#zip').setAttribute('href', 'https://github.com/naidx0/nova/releases/latest/download/Nova-x86_64-pc-windows-msvc.zip');
      document.querySelector('#notes').setAttribute('href', 'https://github.com/naidx0/sequence/releases/latest');
    });
    const faults = await installFaults(page, 'mac');
    assert.equal(faults.filter((f) => /^mac command: .*codeforge/.test(f)).length, 1, faults.join('\n'));
    assert.equal(faults.filter((f) => /^mac zip: .*windows/.test(f)).length, 1, faults.join('\n'));
    assert.equal(faults.filter((f) => /^notes: /.test(f)).length, 1, faults.join('\n'));
    assert.equal(faults.filter((f) => /^not on naidx0\/nova: .*sequence/.test(f)).length, 1, faults.join('\n'));
  } finally {
    await close();
  }
});

test('/install: Copy puts the command on the clipboard and says Copied', { skip }, async () => {
  for (const os of ['mac', 'win']) {
    const { page, problems, close } = await open('/install', { userAgent: UA[os], permissions: ['clipboard-read', 'clipboard-write'] });
    try {
      assert.equal((await page.innerText('#copy')).trim(), 'Copy');
      await page.click('#copy');
      await page.waitForFunction(() => document.querySelector('#copy').innerText.trim() === 'Copied');
      assert.equal(await page.evaluate(() => navigator.clipboard.readText()), COMMANDS[os], `${os}: the clipboard holds the command`);
      // Copied goes back to Copy, so a second press reads as a second copy.
      await page.waitForFunction(() => document.querySelector('#copy').innerText.trim() === 'Copy', null, { timeout: 4000 });
      assert.deepEqual(problems, []);
    } finally {
      await close();
    }
  }
});

test('/install on a phone shows the commands too, and says Nova runs on a Mac or PC', { skip }, async () => {
  const { page, close } = await open('/install', { width: 390, height: 844, userAgent: UA.phone });
  try {
    assert.match(await page.textContent('#elsewhere'), /runs on a Mac or a Windows PC/);
    assert.ok(await page.locator('#command').isVisible());
    assert.deepEqual(await installFaults(page, 'mac'), []);
    await page.click('[role="tab"][data-os="win"]');
    assert.deepEqual(await installFaults(page, 'win'), []);
    const box = await page.locator('.command').boundingBox();
    assert.ok(box.x >= 0 && box.x + box.width <= 390, `the command box fits the phone: ${JSON.stringify(box)}`);
  } finally {
    await close();
  }
});

test('/join shows the code, tries the app, and says what to do when nothing opens', { skip }, async () => {
  const { page, problems, close } = await open(`/join#${CODE.toLowerCase()}`);
  try {
    assert.equal(await page.textContent('#code'), '7ZK4-M2Q9-XT3H-B6NP');
    assert.equal(await page.getAttribute('#state', 'data-state'), 'opening');
    await page.waitForSelector('#missing', { timeout: 6000 });
    assert.equal(await page.getAttribute('#state', 'data-state'), 'missing');
    assert.equal(await page.getAttribute('#missing a', 'href'), '/install');
    const attempts = () => page.evaluate(() => window.inviteAttempts);
    const target = `sequence://join/${CODE}`;
    assert.deepEqual(await attempts(), [target]);
    await page.click('#retry');
    assert.deepEqual(await attempts(), [target, target]);
    assert.equal(await page.getAttribute('#state', 'data-state'), 'opening', 'Open again tries again');
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
});

test('/join without a real code says so and offers the way back', { skip }, async () => {
  for (const route of ['/join', '/join#nope', '/join#7ZK4M2Q9XT3HB6NI']) {
    const { page, close } = await open(route);
    try {
      assert.equal(await page.locator('#bad').count(), 1, route);
      assert.deepEqual(await page.evaluate(() => window.inviteAttempts), []);
      assert.equal(await page.locator('#code').count(), 0, route);
      assert.equal(await page.getAttribute('a.back', 'href'), '/');
    } finally {
      await close();
    }
  }
});

test('the desktop landing uses the aperture and every page ships its icons', { skip }, async () => {
  for (const route of ['/', '/install', '/join']) {
    const html = await (await fetch(`${site.origin}${route}`)).text();
    const icons = [...html.matchAll(/<link rel="(?:icon|apple-touch-icon)" href="([^"]+)"/g)].map((m) => m[1]);
    assert.ok(icons.length >= 3, route);
    for (const href of icons) {
      assert.match(href, /^\/desktop\/(favicon\.svg|icon-(32|180)\.png)$/, `${route} names ${href}`);
      assert.equal((await fetch(`${site.origin}${href}`)).status, 200, href);
    }
  }
});

test('the small pages follow the system: day in light, night in dark', { skip }, async () => {
  for (const colorScheme of ['light', 'dark']) {
    const { page, close } = await open('/install', { colorScheme });
    try {
      assert.equal(await page.getAttribute('html', 'data-mode'), colorScheme);
    } finally {
      await close();
    }
  }
});

test('an address the old site had lands on the front page', { skip }, async () => {
  for (const gone of ['/factory', '/threads.html', '/pointcast', '/benchmarks', '/app/index.html']) {
    const res = await fetch(site.origin + gone, { redirect: 'manual' });
    assert.equal(res.status, 302, gone);
    assert.equal(res.headers.get('location'), '/', gone);
  }
  const { page, close } = await open('/factory');
  try {
    assert.equal(new URL(page.url()).pathname, '/');
    assert.equal(await page.innerText('h1'), 'One workspace.\nEvery agent.');
    assert.equal(await page.getAttribute('.lockup', 'aria-label'), 'Nova');
  } finally {
    await close();
  }
  assert.equal((await fetch(`${site.origin}/no-such-page`)).status, 404, 'an address nobody had is still a 404');
});

test('the desktop landing tells the story in a live workspace and switches theme', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    assert.equal(await page.locator('.hero a[href="/install"]').count(), 1);
    for (const button of await page.locator('.hero .action').all()) {
      assert.ok(await button.evaluate(b => b.clientHeight >= 48 && getComputedStyle(b).borderWidth === '0px'));
    }
    assert.equal(await page.locator('.hero a[href="#project"]').count(), 1);
    // The channel admits human avatars, never full screenshot panels.
    assert.equal(await page.locator('#workspace img:not(.maya), #threads img, #patch img:not(.maya), .selector').count(), 0);
    assert.ok(await page.locator('#workspace img.maya').evaluateAll(rows => rows.length >= 2 && rows.every(img => img.naturalWidth && img.width <= 36)));
    const faces = await page.locator('#workspace .sender .pilot-face').evaluateAll(nodes =>
      nodes.map(el => [getComputedStyle(el).color, el.firstElementChild.getAttribute('d')]));
    assert.notEqual(faces[0][0], faces[1][0]);
    assert.notEqual(faces[0][1], faces[1][1]);
    assert.equal(await page.locator('header .lockup canvas').count(), 1);
    assert.equal(await page.locator('.chapter .narration > span').count(), 0);
    assert.match(await page.locator('#project small').innerText(), /Engineering case study/i);
    assert.equal(await page.locator('#brief .coding video').count(), 1);
    assert.ok(await page.locator('.rig video').evaluate(v => v.playbackRate >= 1.5));
    const chat = page.locator('#workspace figure');
    assert.match(await chat.evaluate(el => getComputedStyle(el).backgroundImage), /radial-gradient/);
    assert.deepEqual(await chat.locator('[data-speaker]').evaluateAll(rows => rows.map(r => r.dataset.speaker)),
      ['Maya Chen', 'You', 'Maya Chen', 'You', 'Atlas', 'Iris', 'Atlas']);
    assert.match(await chat.innerText(), /0.2 m\/s/);
    assert.match(await page.locator('#project').innerText(), /reinforcement learning/i);
    assert.ok(await page.locator('#workspace').evaluate(el => !!(el.compareDocumentPosition(document.querySelector('#brief')) & Node.DOCUMENT_POSITION_FOLLOWING)));
    assert.equal(await chat.locator('.sender .pilot-face').count(), 3);
    assert.match(await page.locator('#brief .coding').innerText(), /Astra/);
    // The live timeline replaces the separate inspector. Every step is reachable on the preview.
    assert.equal(await page.locator('#brief details, #brief .inspector').count(), 0);
    assert.equal(await page.locator('#brief .rig #threads').count(), 1);
    const events = page.locator('#threads button');
    assert.equal(await events.count(), 8);
    for (const event of await events.all()) {
      await event.click();
      assert.equal(await event.getAttribute('aria-pressed'), 'true');
      assert.equal(await page.locator('#threads li:last-child').innerText(), await event.getAttribute('aria-label'));
    }
    assert.match(await page.locator('#threads').innerText(), /Iris/);
    assert.match(await page.locator('.closing').innerText(), /Free and open source/i);
    assert.equal(await page.locator('.closing a[href$="/blob/main/LICENSE"]').count(), 1);
    assert.ok(await page.locator('footer a[href^="#"]').count() >= 5);
    assert.match(await page.locator('.closing [role="tooltip"]').textContent(), /Engineering Pack/);
    assert.ok(await page.locator('.sources a, footer a[href^="#"]').evaluateAll(links => links.every(a => document.querySelector(a.hash))));
    const labels = await events.evaluateAll(btns => btns.map(btn => btn.getAttribute('aria-label')).join(' '));
    assert.match(labels, /Replay.*flight 42.*reward.ts.*100 flights/i);
    assert.deepEqual(await page.locator('.revision-head code').allTextContents(), ['main', 'kite/flight']);
    assert.match(await page.locator('.traces').innerText(), /Before.*40 cm[\s\S]*After.*0 cm/);
    assert.equal(await page.locator('#patch .landings i').count(), 100);
    assert.equal(await page.locator('#patch .landings [data-landed="true"]').count(), 94);
    assert.match(await page.locator('#patch').innerText(), /0.16 m\/s/);
    const surface = () => chat.locator('.window').evaluate(el => getComputedStyle(el).backgroundColor);
    const light = await surface();
    await page.getByRole('button', { name: 'Switch to dark' }).click();
    assert.equal(await page.getAttribute('html', 'data-mode'), 'dark');
    // The dark ground is the app's --bg, #101010, since the app's dark palette went darker.
    await page.waitForFunction(() => getComputedStyle(document.querySelector('#workspace .window')).backgroundColor === 'rgb(16, 16, 16)');
    assert.notEqual(await surface(), light);
    await page.locator('.hero a[href="#project"]').click();
    assert.equal(new URL(page.url()).hash, '#project');
  } finally {
    await close();
  }
});

test('the replay toolbar icons stay compact above the full-width altitude chart', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    for (const width of [1400, 390, 320]) {
      await page.setViewportSize({ width, height: 800 });
      // Chrome can still use the previous viewport's vw gutters on the first frame.
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      const { icons, chart } = await page.locator('.rig').evaluate(el => ({
        icons: [...el.querySelectorAll('.window-bar svg')].map(icon => icon.getBoundingClientRect().width).filter(Boolean),
        chart: el.querySelector('.telemetry svg').getBoundingClientRect().width,
      }));
      assert.ok(icons.length > 0 && icons.every(n => n < 28), icons.join(','));
      assert.ok(chart > 100, width + 'px chart ' + chart);
    }
  } finally { await close(); }
});

test('intro emphasis waits for the center of the viewport', { skip }, async () => {
  const { page, close } = await open('/', { reducedMotion: 'no-preference' });
  try {
    for (const width of [1400, 390]) {
      await page.setViewportSize({ width, height: 800 });
      const weight = ratio => page.locator('.statement h2').evaluate(async (el, r) => {
        const rect = el.getBoundingClientRect();
        window.scrollBy({top: rect.top + rect.height / 2 - innerHeight * r, behavior: 'instant'});
        await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
        return [...el.querySelectorAll('.read-word')].map(w => Number(getComputedStyle(w).fontWeight));
      }, ratio);
      assert.ok((await weight(.8)).every(w => w === 400));
      assert.ok((await weight(.5)).some(w => w > 540));
      assert.ok((await weight(.2)).every(w => w === 475));
    }
  } finally { await close(); }
});

test('Control opens a navigable overview and Pilot research reaches a coding thread', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    const control = page.getByRole('button', { name: 'Control', exact: true });
    assert.equal(await control.count(), 1);
    for (const width of [1280, 320]) {
      await page.setViewportSize({ width, height: 800 });
      // Settle viewport-relative padding before we measure what opening Control moves.
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      await control.evaluate(el => el.scrollIntoView({block: 'center', behavior: 'instant'}));
      const before = await control.boundingBox();
      await control.click();
      assert.deepEqual(await control.boundingBox(), before);
      assert.equal(await control.getAttribute('aria-expanded'), 'true');
      const panel = page.locator('#control-panel');
      assert.ok(await panel.isVisible());
      assert.equal(await panel.locator('a').count(), 4);
      assert.ok(await panel.evaluate(el => {
        const h = document.querySelector('.statement h2').getBoundingClientRect();
        return [...el.children].every(card => {
          const r = card.getBoundingClientRect();
          return r.left >= 0 && r.right <= innerWidth && (r.bottom <= h.top || r.top >= h.bottom || r.right <= h.left || r.left >= h.right);
        });
      }));
      await page.keyboard.press('Escape');
      assert.ok(await panel.isHidden());
    }
    assert.equal(await page.locator('#workspace .jobs, #brief .coding-chat .pilot-face, #threads .jobs').count(), 0);
    assert.equal(await page.locator('#research .research-doc li').count(), 3);
    assert.match(await page.locator('#research .composer').innerText(), /landing.md/);
    assert.match(await page.locator('#research').innerText(), /landing.md/);
    await page.locator('#research .thread-ticket').click();
    assert.equal(new URL(page.url()).hash, '#brief');
    assert.match(await page.locator('#brief .coding').innerText(), /landing.md/);
    assert.match(await page.locator('#parallax').innerText(), /Git/);
    // Replay is the primary action in this preview. The fix is inspected under Parallax.
    assert.equal(await page.getByRole('button', { name: 'Source', exact: true }).count(), 0);
    assert.match(await page.locator('#parallax .diff').innerText(), /reward/);
    await page.getByRole('button', { name: 'Replay flight 42', exact: true }).click();
    await page.waitForFunction(() => document.querySelector('.rig video').currentTime > 0);
    assert.ok(await page.locator('#brief .rig video').isVisible());
  } finally { await close(); }
});

test('the Pilot points at Task and the brief opens in a running coding thread', { skip }, async () => {
  const { page, close } = await open('/', { reducedMotion: 'no-preference' });
  try {
    const task = page.locator('#research').getByRole('link', { name: 'Task', exact: true });
    assert.equal(await task.count(), 1);
    await task.evaluate(el => el.scrollIntoView({ block: 'center', behavior: 'instant' }));
    const sensors = page.locator('#research pre');
    await page.waitForFunction(() => document.querySelector('#research figure').dataset.playing === 'true');
    assert.ok(await sensors.isVisible());
    assert.match(await sensors.innerText(), /contact +false/);
    assert.equal(await page.locator('.research .lookup .shimmer').count(), 1);
    await page.waitForFunction(() => document.querySelector('#research figure').dataset.step === '2');
    assert.match(await page.locator('.research-doc .shimmer').innerText(), /landing.md/);
    await page.waitForFunction(() => document.querySelector('#research figure').dataset.step === '3');
    assert.match(await sensors.innerText(), /contact +true/);
    await page.waitForFunction(() => {
      const pointer = document.querySelector('.task-pointer').getBoundingClientRect();
      const target = document.querySelector('#research .composer a').getBoundingClientRect();
      return pointer.left > target.left && pointer.left < target.right &&
        pointer.top > target.top && pointer.top < target.bottom && Number(getComputedStyle(document.querySelector('.task-pointer')).opacity) > .7;
    }, null, { timeout: 1800 });
    await page.waitForFunction(() => document.querySelector('#research figure').dataset.step === '4');
    assert.match(await page.locator('#research .composer').innerText(), /landing.md/);
    await task.click();
    assert.equal(new URL(page.url()).hash, '#brief');
    await page.waitForFunction(() => document.querySelector('.coding .reply').dataset.visible === 'false');
    await page.waitForFunction(() => document.querySelector('.coding .reply').dataset.visible === 'true', null, { timeout: 5000 });
    assert.match(await page.locator('.coding .reply').innerText(), /40 cm/);
  } finally { await close(); }
});

test('dark mode uses neutral ink on the print and the aperture responds to the pointer', { skip }, async () => {
  const { page, close } = await open('/', {colorScheme: 'dark', reducedMotion: 'no-preference'});
  try {
    const hero = page.locator('.hero canvas');
    const blue = () => hero.evaluate(el => {
      const pixels = el.getContext('2d').getImageData(0, 0, el.width, el.height).data;
      return pixels.some((v, i) => i % 4 === 2 && v - pixels[i - 2] > 40);
    });
    // The site's one accent is the app's violet, kept for what needs a person, so the pointer lifts
    // the dots in a second neutral rather than a colour: the print stays grey through the response.
    const lifted = () => hero.evaluate(el => {
      const pixels = el.getContext('2d').getImageData(0, 0, el.width, el.height).data;
      let grey = 0;
      for (let i = 0; i < pixels.length; i += 4) if (pixels[i + 3] > 64 && pixels[i] > 60 && pixels[i] < 200) grey++;
      return grey;
    });
    assert.ok(!await blue());
    const rest = await lifted();
    const bounds = await hero.boundingBox();
    await page.mouse.move(bounds.x + bounds.width * .74, bounds.y + bounds.height * .26);
    await page.waitForTimeout(350);
    assert.ok(!await blue());
    assert.ok(await lifted() > rest + 40, 'the pointer lifts the dots under it');
    await page.mouse.move(1, 1);
    await page.waitForTimeout(1050);
    assert.ok(!await blue());
    const plate = page.locator('#project canvas');
    await plate.scrollIntoViewIfNeeded();
    assert.ok(await plate.evaluate(el => {
      const rgba = el.getContext('2d').getImageData(0, 0, el.width, el.height).data;
      return rgba.every((v, i) => i % 4 !== 2 || Math.abs(v - rgba[i - 2]) < 5);
    }));
  } finally { await close(); }
});

test('inline definitions align their icons and text with the surrounding line', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    for (const width of [1280, 390, 320]) {
      await page.setViewportSize({width, height: 800});
      // Let the viewport gutters and paragraph wrapping settle before measuring the baseline.
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      const offsets = await page.locator('.term button').evaluateAll(buttons => buttons.map(button => {
        const center = rect => rect.top + rect.height / 2;
        const marker = document.createElement('span');
        marker.style.cssText = 'display:inline-block;width:0;vertical-align:baseline';
        button.parentElement.after(marker);
        const line = marker.getBoundingClientRect().top;
        marker.remove();
        const label = document.createRange();
        label.selectNodeContents(button.lastChild);
        const box = button.getBoundingClientRect();
        return [Math.abs(center(box) - center(button.firstElementChild.getBoundingClientRect())),
          Math.abs(center(box) - center(label.getBoundingClientRect())), Math.abs(line - center(box) - parseFloat(getComputedStyle(button).fontSize) * .36)];
      }));
      for (const shifts of offsets) assert.ok(shifts.every(x => x < 1.75), width + 'px ' + shifts);
    }
  } finally { await close(); }
});

test('inline definitions open on hover and keyboard focus and close on Escape', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    const term = page.getByRole('button', { name: 'Parallax', exact: true });
    assert.equal(await term.count(), 1);
    const tip = page.getByRole('tooltip');
    assert.equal(await tip.count(), 0);
    await term.hover();
    assert.match(await tip.innerText(), /changes/);
    assert.equal(await tip.evaluate(el => getComputedStyle(el).borderRadius), '0px');
    assert.match(await page.locator('#brief .term').filter({ hasText: 'Codex' }).locator('[role="tooltip"]').textContent(), /subscription/);
    assert.equal(await tip.getAttribute('id'), await term.getAttribute('aria-describedby'));
    await page.mouse.move(0, 0);
    assert.equal(await tip.count(), 0);
    await term.focus();
    await tip.waitFor();
    await page.keyboard.press('Escape');
    assert.equal(await tip.count(), 0);
  } finally {
    await close();
  }
});

test('chart labels and inline definitions fit on a small touch screen without shifting the story', { skip }, async () => {
  const { page, close } = await open('/', { width: 320, height: 600, hasTouch: true });
  try {
    const tip = page.getByRole('tooltip');
    const labelsFit = await page.locator('.traces svg text').evaluateAll(labels => labels.every(label => {
      const box = label.getBBox();
      return box.x >= 0 && box.x + box.width <= label.ownerSVGElement.viewBox.baseVal.width;
    }));
    assert.ok(labelsFit, 'altitude and touchdown labels must fit at phone width');
    const terms = page.locator('.narration .term button');
    assert.ok(await terms.count() >= 5);
    for (const button of await terms.all()) {
      await button.evaluate(b => b.scrollIntoView({ block: 'center', behavior: 'instant' }));
      const before = await button.boundingBox();
      await button.tap();
      const box = await tip.boundingBox();
      assert.ok(box && box.x >= 0 && box.x + box.width <= 320 && box.y >= 0 && box.y + box.height <= 600);
      assert.deepEqual(await button.boundingBox(), before);
      await page.touchscreen.tap(1, 1);
      assert.equal(await tip.count(), 0);
    }
  } finally {
    await close();
  }
});

test('the activity card overlaps the replay without covering the drone or telemetry', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    for (const width of [320, 390, 620, 960, 1400]) {
      await page.setViewportSize({width, height: 800});
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      const card = page.locator('.rig #threads');
      assert.equal(await card.count(), 1);
      const video = await page.locator('.rig video').boundingBox();
      const meter = await page.locator('.telemetry').boundingBox();
      const box = await card.boundingBox();
      assert.ok(box.y > video.y + video.height * .55 && box.y < video.y + video.height);
      assert.ok(box.y + box.height <= meter.y + 1);
      assert.ok(box.x >= video.x && box.x + box.width <= video.x + video.width + 1);
      for (const button of await card.locator('button').all()) {
        await button.click();
        assert.ok(await card.evaluate(el => [...el.querySelectorAll('li, button')].every(node =>
          node.scrollWidth <= node.clientWidth + 1 && node.getBoundingClientRect().bottom <= el.getBoundingClientRect().bottom + 1)));
      }
    }
  } finally { await close(); }
});

test('the drone walkthrough stays inline and can be explored without motion', { skip }, async () => {
  const { page, problems, close } = await open('/');
  try {
    assert.equal(await page.locator('#workspace a[href$=".webp"]').count(), 0);
    assert.equal(await page.locator('.rig video').evaluate(v => v.paused), true);
    const activity = page.locator('#threads button');
    await activity.first().click();
    assert.match(await page.locator('#threads').innerText(), /Maya/);
    await activity.nth(1).click();
    assert.match(await page.locator('#threads').innerText(), /MCP/);
    assert.match(await page.locator('.research').innerText(), /Firecrawl/);
    assert.equal(await page.locator('#brief video').count(), 1);
    assert.equal(await page.locator('.rig .telemetry svg').count(), 1);
    assert.deepEqual(await page.locator('#plans ul:first-child li').allTextContents(), [...TOOLS.map(t => t.name), 'Gemini CLI', 'Kiro']);
    assert.equal(await page.locator('.hero p').innerText(), await page.locator('meta[name="description"]').getAttribute('content'));
    await page.evaluate(() => document.fonts.ready);
    assert.deepEqual(await page.evaluate(() => ['h1', '.hero p', '.action', '.desktop code'].map(s =>
      getComputedStyle(document.querySelector(s)).fontFamily.split(',')[0].replaceAll('"', ''))), ['Geist', 'Geist', 'Geist', 'Geist Mono']);
    assert.equal(await page.locator('#project input, #parallax button:not([aria-describedby]), #connect button:not([aria-describedby])').count(), 0);
    assert.match(await page.locator('#brief').innerText(), /drone/i);
    assert.match(await page.locator('#connect output').innerText(), /passed/i);
    assert.match(await page.locator('#parallax output').innerText(), /landed/i);
    await page.locator('#notify button').click();
    assert.match(await page.locator('.alert').innerText(), /Approve/);
    await page.locator('#notify button').click();
    assert.match(await page.locator('.alert').innerText(), /complete/i);
    assert.equal(await page.locator('.desktop a[href$=".webp"]').count(), 0);
    assert.ok(await page.locator('#notify').isVisible());
    assert.equal(await page.evaluate(() => document.getAnimations().filter(a => a.playState === 'running').length), 0);
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
});

test('runtime figures distinguish fields, command counts and first-check timings', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    const plots = page.locator('.benchmark');
    assert.equal(await plots.count(), 3);
    assert.match(await plots.first().innerText(), /Chat history/);
    assert.equal(await page.locator('.memory .query').count(), 3);
    assert.equal(await page.locator('.memory .layer[data-on="true"]').count(), 3);
    assert.match(await page.locator('.memory output').textContent(), /reward.ts/);
    assert.match(await page.locator('.diff').textContent(), /contact && speed < 0.2/);
    assert.deepEqual(await plots.locator('figure').evaluateAll(nodes => nodes.map(node => node.getAttribute('aria-label'))), [
      'Handoff fields retained', 'Commands run', 'Time to first check',
    ]);
    assert.deepEqual(await plots.locator('data').evaluateAll(nodes => nodes.map(node => Number(node.value))), [3, 8, 607, 338, 253.5, 167.5]);
    assert.deepEqual(await plots.first().locator('.fields').evaluateAll(rows => rows.map(row =>
      [row.children.length, row.querySelectorAll('[data-kept="true"]').length])), [[8, 3], [8, 8]]);
    assert.deepEqual(await plots.locator('.waffle').evaluateAll(rows => rows.map(row =>
      [...row.children].reduce((sum, cell) => sum + Number(cell.dataset.commands), 0))), [607, 338]);
    // Check tenths of a millisecond. CSS serializes the percentage just below the half-ms boundary.
    assert.deepEqual(await plots.locator('.timeline').evaluateAll(rows => rows.map(row =>
      [row.dataset.setup, row.dataset.total, Math.round(parseFloat(row.firstElementChild.style.width) * 30) / 10])),
      [['113.5', '253.5', 253.5], ['146.5', '167.5', 167.5]]);
    assert.equal(await plots.locator('.fields i[title]').count(), 16);
    assert.equal(await plots.locator('details').count(), 0);
  } finally {
    await close();
  }
});

test('drone story plays on entry and pauses globally', { skip }, async () => {
  const { page, close } = await open('/', { reducedMotion: 'no-preference' });
  try {
    assert.equal(await page.locator('header .lockup span').evaluate(el => getComputedStyle(el).animationName), 'none');
    assert.equal(await page.locator('.aperture img').count(), 0);
    const field = page.locator('.hero canvas');
    assert.equal(await field.count(), 1);
    const pixels = () => field.evaluate(el => el.getContext('2d').getImageData(
      Math.floor(el.width * .72), Math.floor(el.height * .32), 90, 90).data.join());
    const start = await pixels();
    await page.waitForTimeout(250);
    assert.notEqual(await pixels() === start, true);
    assert.equal(await page.locator('#brief .rig video').count(), 1);
    for (const selector of ['.rig', '#workspace figure', '.coding', '.traces', '.network', '.phone']) {
      const scene = page.locator(selector);
      await scene.evaluate(el => el.scrollIntoView({ block: 'center', behavior: 'instant' }));
      await page.waitForFunction(s => document.querySelector(s).dataset.step === '1', selector, { timeout: 5500 });
      if (selector === '.coding') {
        assert.match(await page.locator('#threads').innerText(), /MCP/);
        assert.ok(await page.locator('.coding-chat .shimmer').isVisible());
        await page.waitForFunction(() => document.querySelector('.coding').dataset.step === '4', null, { timeout: 6200 });
        assert.match(await page.locator('#threads').innerText(), /40 cm/);
        await page.locator('.rig button[aria-label="Replay flight 42"]').click();
        assert.equal(await scene.getAttribute('data-step'), '0');
      }
      if (selector === '.rig') {
        await page.waitForFunction(() => document.querySelector('.rig video').currentTime > 0);
      }
      if (selector === '#workspace figure') {
        assert.ok(await scene.locator('[data-speaker="Atlas"]').first().isVisible());
        assert.ok(await scene.locator('[data-speaker="Maya Chen"]').first().isVisible());
        assert.ok(await scene.locator('[data-speaker="Iris"]').isHidden());
        await page.waitForFunction(() => document.querySelectorAll('#workspace .bubble .word').length > 4
          && Array.from(document.querySelectorAll('#workspace .message[data-visible="true"] .word')).some(w => Number(getComputedStyle(w).opacity) < 1));
        assert.ok(await page.locator('.rig video').evaluate(v => v.paused));
      }
    }
    await page.locator('.alert').click();
    await page.locator('.pipeline').waitFor({timeout: 2000});
    await page.getByRole('button', { name: 'Pause motion' }).click();
    const still = await page.locator('.phone').getAttribute('data-step');
    await page.waitForTimeout(3200);
    assert.equal(await page.locator('.phone').getAttribute('data-step'), still);
    await page.getByRole('button', { name: 'Play motion' }).click();
    await page.waitForFunction(n => document.querySelector('.phone').dataset.step !== n, still);
  } finally {
    await close();
  }
});

test('scrolling into a benchmark preserves the full command counts', { skip }, async () => {
  const { page, close } = await open('/', { reducedMotion: 'no-preference' });
  try {
    const figure = page.locator('#parallax figure');
    await figure.evaluate(el => window.scrollBy({top: el.getBoundingClientRect().bottom - innerHeight + 60, behavior: 'instant'}));
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    assert.deepEqual(await figure.locator('.waffle').evaluateAll(rows => rows.map(r => getComputedStyle(r).clipPath)), ['none', 'none']);
    const [before, after] = await figure.locator('.waffle').evaluateAll(rows => rows.map(row =>
      [...row.querySelectorAll('i')].reduce((total, bar) => total + bar.getBoundingClientRect().width, 0)));
    assert.ok(before > 0 && Math.abs(after / before - 338 / 607) < 0.005);
  } finally {
    await close();
  }
});

test('the Kite print resolves to two inks and reveals the simulator on hover', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    const plate = page.locator('#project canvas');
    assert.equal(await plate.count(), 1);
    await plate.scrollIntoViewIfNeeded();
    const colors = () => plate.evaluate(el => {
      const rgba = el.getContext('2d').getImageData(0, 0, el.width, el.height).data;
      return new Set(new Uint32Array(rgba.buffer)).size;
    });
    await page.waitForFunction(() => document.querySelector('#project canvas').width > 300);
    assert.equal(await colors(), 2);
    await plate.hover();
    assert.ok(await colors() > 50);
    await page.mouse.move(1, 1);
    assert.equal(await colors(), 2);
  } finally { await close(); }
});

test('the footer draws the Nova blueprint and reacts to the pointer', { skip }, async () => {
  const { page, close } = await open('/', { reducedMotion: 'no-preference' });
  try {
    const word = page.getByRole('link', { name: 'Nova, back to top' });
    const canvas = word.locator('canvas');
    assert.equal(await canvas.count(), 1);
    await word.evaluate(el => el.scrollIntoView({ block: 'center', behavior: 'instant' }));
    await page.waitForFunction(() => document.querySelector('.signature canvas').width > 300);
    // The lens fills the letters in the footer's own ink: no colour, only more of the drawing inked.
    const tinted = () => canvas.evaluate(el => {
      const pixels = el.getContext('2d').getImageData(0, 0, el.width, el.height).data;
      let blue = 0, ink = 0;
      for (let i = 0; i < pixels.length; i += 4) {
        if (pixels[i + 3] > 64) ink++;
        if (pixels[i + 2] - pixels[i] > 35) blue++;
      }
      return { blue, ink, coverage: ink / (pixels.length / 4) };
    });
    const still = await tinted();
    assert.ok(still.coverage > .1 && still.coverage < .48);
    assert.equal(still.blue, 0);
    await canvas.hover({position: {x: 24, y: 55}});
    await page.waitForTimeout(250);
    const lit = await tinted();
    assert.equal(lit.blue, 0);
    assert.ok(lit.ink > still.ink + 40, 'the pointer inks the letters under it');
    await page.mouse.move(0, 0);
    await page.waitForTimeout(750);
    assert.deepEqual(await tinted(), still);
    await word.click();
    assert.equal(new URL(page.url()).hash, '#top');
  } finally { await close(); }
});

test('the hero keeps the header aperture legible inside moving data and holds its pose when paused', { skip }, async () => {
  const { page, close } = await open('/');
  try {
    const hero = page.locator('.hero canvas');
    // Compare the resting globe to the actual header mask. A plain sphere has no blade contrast.
    const contrast = () => hero.evaluate(async el => {
      const logo = new Image();
      logo.src = getComputedStyle(document.querySelector('header .lockup span')).maskImage.slice(5, -2);
      await logo.decode();
      const mask = document.createElement('canvas');
      mask.width = mask.height = 100;
      const ctx = mask.getContext('2d');
      ctx.drawImage(logo, 0, 0, 100, 100);
      const shape = ctx.getImageData(0, 0, 100, 100).data;
      const radius = Math.min(el.width * .176, el.height * .38);
      const pixels = el.getContext('2d').getImageData(0, 0, el.width, el.height).data;
      const sums = [0, 0], counts = [0, 0];
      for (let y = 0; y < el.height; y++) for (let x = 0; x < el.width; x++) {
        const u = (x - el.width * .74) / (radius * .95);
        const v = (y - el.height * .49) / (radius * .95);
        if (u * u + v * v > .95) continue;
        const cell = Math.floor(50 + v * 50) * 100 + Math.floor(50 + u * 50);
        const blade = Number(shape[4 * cell + 3] > 128);
        sums[blade] += pixels[4 * (y * el.width + x) + 3];
        counts[blade]++;
      }
      return sums[1] / counts[1] - sums[0] / counts[0];
    });
    assert.ok(await contrast() > 65, 'the eight blades stand out from the surrounding dots');
    const frame = () => hero.evaluate(el => el.toDataURL());
    const initial = await frame();
    await page.getByRole('button', { name: 'Play motion' }).click();
    await page.waitForTimeout(2200);
    await page.getByRole('button', { name: 'Pause motion' }).click();
    assert.ok(await contrast() > 65, 'data flows around the upright aperture');
    const paused = await frame();
    assert.ok(initial !== paused);
    await page.waitForTimeout(220);
    assert.ok(paused === await frame());
  } finally {
    await close();
  }
});
