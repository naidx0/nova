/**
 * THE BUILT SITE, DRIVEN. Chrome opens the dist/ that `npm run build` left, served the way Pages serves
 * it, and does what a visitor does: answers Nova until the company is set up, walks into its rooms,
 * presses what the cards offer, follows every link, opens an invite, and visits an address the old
 * site had.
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
const { TOOLS, PLUGS, sceneWords } = await load('@/landing/works-with');
const { pilot } = await load('@/brand/pilots');
const { ASKS, BRAIN_SOURCES } = await load('@/landing/corpus');
const { ROWS, COLUMNS } = await load('@/landing/Compare');
const { OFFERS, MODES, JOBS, SOURCES } = await load('@/hello/script');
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

/** Scrolls so the top of `selector` sits `offset` px below the top of the window. */
const bring = (page, selector, offset = 0) =>
  page.evaluate(
    ([s, o]) => {
      const el = document.querySelector(s);
      window.scrollTo(0, el.getBoundingClientRect().top + window.scrollY - o);
    },
    [selector, offset],
  );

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
    for (const route of ['/', '/?demo', '/install', `/join#${CODE}`]) {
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

/** Waits until Nova has asked for `step` and is listening again. */
const answered = (page, step) => page.waitForSelector(`.hl[data-step="${step}"][data-busy="false"]`);
/** Types an answer to Nova (or sends the one it offers) and waits for the step after it. */
async function say(page, text, then) {
  const box = page.locator('.hl[data-phase="arrival"] .hl-arrival input, .hl[data-phase="app"] .hl-win .hl-foot input');
  if (text) await box.fill(text);
  await box.press('Enter');
  await answered(page, then);
}
const sideNames = (page, section) => page.locator(`.hl-side .nv-sec:has(.nv-sec-name:text-is("${section}"))`).locator('.nv-two b, .nv-row > span:last-child, .nv-crow b').allTextContents();

test('the page opens on Nova and a question already asked; the first answer opens the app in a window that floats, and the page still scrolls under it', { skip }, async () => {
  const { page, problems, close } = await open('/?demo');
  try {
    // Nova's name in the greeting is the logo itself, and it is read out as the name. No mark floats over the headline.
    assert.match(await page.textContent('h1'), /^(Morning|Afternoon|Evening)\. I’m \.$/);
    assert.equal(await page.getAttribute('h1 .hl-name', 'aria-label'), 'Nova');
    const [name, h1] = await Promise.all(['h1 .hl-name', 'h1'].map((sel) => page.locator(sel).boundingBox()));
    assert.ok(name.width > h1.width / 4 && name.y >= h1.y - 2 && name.y + name.height <= h1.y + h1.height + 8, `the name ${JSON.stringify(name)} is not set on the headline's line ${JSON.stringify(h1)}`);
    assert.equal(await page.locator('.hl-nova').count(), 0);
    // The word nova is said once on the first screen, in the greeting. The top bar carries the n by itself.
    assert.equal(await page.locator('.mw-nav-brand .pilot svg').count(), 1, 'the top bar carries the n');
    assert.equal(await page.locator('.mw-nav .wordmark, .mw-nav .wordmark-live').count(), 0, 'and not the word');
    const n = await page.locator('.mw-nav-brand .pilot').boundingBox();
    assert.ok(n.width >= 40 && n.width <= 48 && n.y >= 0 && n.y + n.height <= 64, JSON.stringify(n));
    assert.equal(await page.getAttribute('.hl', 'data-phase'), 'arrival');
    assert.match(await page.innerText('.hl-arrival-q'), /^Which AI plans do you already pay for\?$/, 'the question stands by itself over the box');
    assert.ok((await page.locator('.hl-arrival .hl-composer').boundingBox()).height >= 64, 'the box is big enough to be the thing to use');
    assert.equal(await page.locator('.hl-hint, .hl-kbd').count(), 0, 'no small print under the box, and no key named in it');
    assert.equal(await page.getAttribute('.hl-arrival input', 'placeholder'), OFFERS.plans, 'the box offers an answer');
    const tiles = page.locator('.hl-arrival .hl-tiles button');
    assert.deepEqual((await tiles.allTextContents()).map((t) => t.trim()), [...TOOLS.map((t) => t.name), 'Another one'], 'every plan, and one that is not on the list');
    assert.equal(await page.locator('.hl-win').isVisible(), false, 'no window until there is an answer');
    // Tiles add up to the answer the box will send.
    assert.equal(await tiles.locator('.hl-tick').count(), TOOLS.length + 1, 'every choice carries a ring to fill');
    await tiles.filter({ hasText: 'Cursor' }).click();
    await tiles.filter({ hasText: 'Grok' }).click();
    assert.deepEqual((await page.locator('.hl-arrival .hl-tiles button[aria-pressed="true"]').allTextContents()).map((t) => t.trim()), ['Grok', 'Cursor']);
    assert.equal(await page.getAttribute('.hl-arrival input', 'placeholder'), 'Cursor and Grok');
    await page.keyboard.press('Enter');
    await answered(page, 'team');
    assert.equal(await page.getAttribute('.hl', 'data-phase'), 'app');
    const box = await page.locator('.hl-win').boundingBox();
    assert.ok(box.x > 0 && box.y > 0 && box.x + box.width < 1280 && box.y + box.height < 800, `the window floats inside the first screen: ${JSON.stringify(box)}`);
    const said = (await page.locator('.hl-feed .nv-bub').allTextContents()).map((t) => t.trim());
    assert.match(said[0], /I’m Nova, your first Pilot\.$/);
    assert.match(said[1], /Which AI plans/, 'what was asked on the sky is in the window');
    assert.equal(said[2], 'Cursor and Grok');
    assert.deepEqual(await page.locator('.hl-pane .nv-setrow b').allTextContents(), ['Grok', 'Cursor'], 'the plans it heard, beside the chat');
    // The page is still a page: it scrolls, and the sections are under the window.
    const top = await page.evaluate(() => document.querySelector('#company').getBoundingClientRect().top + window.scrollY);
    assert.ok(top > box.y + box.height, 'the company section starts under the window');
    // The wheel over the talk goes on to the page once the talk has no more to scroll.
    const talk = await page.locator('.hl-scroll').boundingBox();
    await page.mouse.move(talk.x + talk.width / 2, talk.y + talk.height / 2);
    await page.mouse.wheel(0, 700);
    await page.waitForFunction(() => window.scrollY > 300);
    // The pane beside the talk stays: nothing shuts it.
    assert.equal(await page.locator('.hl-pane-btn').count(), 0);
    assert.equal(await page.locator('.hl-pane').isVisible(), true);
    assert.equal(await page.locator('.hl-hint, .hl-kbd').count(), 0, 'no small print in the window either');
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
});

test('typing with nothing clicked goes into Nova’s box: the words land there and a space does not scroll the page away', { skip }, async () => {
  const { page, problems, close } = await open('/?demo');
  try {
    assert.equal(await page.evaluate(() => document.activeElement === document.body), true, 'nothing is focused when the page opens');
    await page.keyboard.type('claude and devin');
    assert.equal(await page.inputValue('.hl-arrival input'), 'claude and devin');
    assert.equal(await page.evaluate(() => window.scrollY), 0, 'the page stayed at the top');
    await page.keyboard.press('Enter');
    await answered(page, 'team');
    const heard = TOOLS.filter((t) => t.key === 'claude-code' || t.key === 'devin').map((t) => t.name);
    assert.deepEqual(await page.locator('.hl-pane .nv-setrow b').allTextContents(), heard, 'both plans it was told, in the product’s order');
    // Further down, the keys belong to the page again: a space scrolls, and nothing is typed for the visitor.
    await page.evaluate(() => document.activeElement?.blur());
    await bring(page, '#compare');
    const before = await page.evaluate(() => window.scrollY);
    await page.keyboard.type('a b');
    await page.waitForFunction((y) => window.scrollY > y, before);
    assert.equal(await page.inputValue('.hl-win .hl-foot input'), '', 'nothing was typed into the box from down the page');
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
});

test('five answers build the company: the sidebar fills, each answer opens its thing, one approval is asked, and the receipt lists it all', { skip }, async () => {
  const { page, problems, close } = await open('/?demo');
  try {
    const pane = () => page.innerText('.hl-pane-in > .t-label');
    assert.deepEqual(await sideNames(page, 'Pilots'), ['Nova']);
    await say(page, '', 'team');
    assert.match(await pane(), /Models/i);
    await say(page, '', 'jobs');
    assert.match(await pane(), /Members/i);
    assert.deepEqual(await sideNames(page, 'People'), ['You']);
    assert.equal(await page.locator('.hl-side .nv-sec-name:text-is("Channels")').count(), 0, 'one person has no channels');
    await say(page, '', 'brain');
    assert.match(await pane(), /Pilots/i);
    assert.deepEqual(await sideNames(page, 'Pilots'), ['Nova', 'Shipper', 'Messenger'], 'the offered answer hires for code and the inbox');
    assert.equal(await page.locator('.hl-feed .nv-mention').count(), 2, 'the hires are named in the reply');
    await say(page, '', 'rules');
    assert.match(await pane(), /Brain/i);
    const modes = page.locator('.hl-win .hl-tiles button');
    assert.deepEqual((await modes.allTextContents()).map((t) => t.trim()), MODES.map((m) => m.label));
    assert.equal(await modes.locator('svg').count(), MODES.length, 'each way of working has its icon');
    await say(page, '', 'run');
    assert.match(await pane(), /Approvals/i);
    assert.match(await page.innerText('.nv-approval'), /Deploy the pricing page to production\?/);
    assert.equal(await page.locator('.hl-summary').count(), 0, 'nothing is finished before the answer');
    await page.click('.nv-approval >> text=Approve');
    await answered(page, 'done');
    assert.equal(await page.locator('.nv-approval').count(), 0);
    // The first hire is opened for the visitor, so going back to Nova shows the receipt.
    await page.waitForSelector('.hl[data-view="pilot shipper"]');
    await page.click('.hl-side >> text=Nova');
    assert.match(await page.innerText('.hl-feed .mark'), /OK’d/);
    const receipt = (await page.locator('.hl-summary dd').allTextContents()).map((t) => t.trim());
    assert.deepEqual([receipt[0], receipt[1], receipt[3], receipt[4]], ['Claude Code and Codex', 'You', 'Slack, Notion and Claude chats', 'Auto']);
    assert.equal(await page.locator('.hl-summary .hl-faces .pilot').count(), 3);
    assert.equal(await page.getAttribute('.hl-summary a', 'href'), '/install');
    // The thread is a room: the run that was approved is on record, and the next one can be run from here.
    await page.click('.hl-side .hl-plain');
    await page.waitForSelector('.hl[data-view="thread"]');
    assert.equal((await page.innerText('.hl-win .nv-room')).trim(), 'Deploy the pricing page');
    const steps = () => page.locator('.hl-feed .hl-step').evaluateAll((els) => els.map((e) => e.innerText.replace(/\s+/g, ' ').trim()));
    assert.deepEqual(await steps(), ['Ran the tests 14 passed', 'Built the page 41 s', 'Checked the phone layout Skipped', 'Deployed to production Done']);
    assert.match(await page.innerText('.hl-pane .hl-thread'), /Deploy the pricing page/, 'its receipt is beside it');
    await page.locator('.hl-win .hl-foot input').press('Enter');
    await page.waitForSelector('.hl-feed .nv-approval');
    assert.match(await page.innerText('.hl-feed .nv-approval'), /Deploy the annual plan to production\?/);
    assert.deepEqual((await steps()).slice(4), ['Read 4 files web/pricing', 'Ran the tests 15 passed', 'Built the page 39 s'], 'it stopped before production');
    assert.deepEqual(await page.locator('.hl-diff code').evaluateAll((cs) => cs.map((c) => c.dataset.sign)), ['-', '+', '+', '+'], 'the change is shown');
    assert.equal(await page.getAttribute('.hl-win .hl-foot input', 'placeholder'), 'Approve');
    await page.click('.hl-feed .nv-approval >> text=Approve');
    await page.waitForSelector('.hl-feed .nv-receipt');
    assert.equal((await steps()).at(-1), 'Deployed to production Done');
    assert.deepEqual((await page.locator('.hl-feed .nv-receipt dd').allTextContents()).map((t) => t.trim()), ['Claude Code', '3 min', '+6 -1', 'You']);
    assert.equal(await page.locator('.hl-feed .nv-approval').count(), 0);
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
});

test('Nova reads what is typed, asks again when it cannot, takes one step back, and the mark in the top bar starts over', { skip }, async () => {
  const { page, problems, close } = await open('/?demo');
  try {
    await say(page, 'purple elephants', 'plans');
    assert.match(await page.locator('.hl-feed .nv-bub').last().innerText(), /didn’t catch a plan/);
    assert.equal(await page.locator('.hl-pane-in').count(), 0, 'nothing is set up from an answer it did not understand');
    await say(page, 'devin and another one', 'team');
    assert.deepEqual(await page.locator('.hl-pane .nv-setrow b').allTextContents(), ['Devin', 'The next one']);
    await say(page, 'we are a team of 6', 'jobs');
    assert.deepEqual(await sideNames(page, 'Channels'), ['general', 'launch']);
    assert.deepEqual(await sideNames(page, 'People'), ['You', 'Dana', 'Sam', 'Priya']);
    // One step back: the team is gone and the question is asked again.
    await page.click('.hl-back');
    await answered(page, 'team');
    assert.equal(await page.locator('.hl-side .nv-sec-name:text-is("Channels")').count(), 0);
    assert.match(await page.locator('.hl-feed .nv-bub').last().innerText(), /just you, or a team\?/);
    assert.match(await page.innerText('.hl-pane-in > .t-label'), /Models/i, 'the pane is back where it was too');
    await say(page, 'just me', 'jobs');
    await say(page, 'research, design and writing', 'brain');
    assert.deepEqual(await sideNames(page, 'Pilots'), ['Nova', 'Scout', 'Maker', 'Writer']);
    await say(page, 'supermemory and granola', 'rules');
    assert.match(await page.innerText('.hl-pane'), /Supermemory/i);
    // Full access asks nothing: the run goes through and the setup ends.
    await say(page, 'full access', 'done');
    assert.equal(await page.locator('.nv-approval').count(), 0);
    await page.click('.hl-side >> text=Nova');
    assert.deepEqual((await page.locator('.hl-summary dd').allTextContents()).map((t) => t.trim()).filter(Boolean), ['Devin', 'You', 'Granola and Supermemory', 'Full access']);
    // Starting over, from the mark in the page's top bar.
    await page.click('.mw-nav-brand');
    await page.waitForSelector('.hl[data-phase="arrival"][data-step="plans"]');
    assert.equal(await page.locator('.hl-feed .nv-bub').count(), 0);
    assert.equal(await page.locator('.hl-win').isVisible(), false);
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
});

test('after the setup every row opens: a hire answers one job, a channel has people and Pilots in it, a thread opens beside it, and a friend’s Pilot asks yours', { skip }, async () => {
  const { page, problems, close } = await open('/?demo', { width: 1440, height: 900 });
  try {
    await say(page, '', 'team');
    await say(page, 'a team', 'jobs');
    await say(page, 'code and research', 'brain');
    await say(page, '', 'rules');
    await say(page, 'full access', 'done');
    const room = () => page.innerText('.hl-win .nv-room');
    const lines = async () => (await page.locator('.hl-feed .nv-bub').allTextContents()).map((t) => t.trim());
    const settled = () => page.waitForFunction(() => !document.querySelector('.hl-win .nv-send')?.disabled);
    // The first hire is opened, says who it is and what it runs on, and does the job it is offered.
    await page.waitForSelector('.hl[data-view="pilot shipper"]');
    assert.equal((await room()).trim(), 'Shipper');
    await settled();
    assert.match((await lines())[0], /^Hi\. I’m Shipper\./);
    assert.match((await lines())[1], /I run on your Claude Code plan/);
    assert.equal((await lines()).length, 2, 'it says hello once');
    await page.locator('.hl-win .hl-foot input').press('Enter');
    await settled();
    assert.match((await lines()).at(-1), /^Done\. 14 tests passed\./);
    assert.match(await page.innerText('.hl-feed .nv-work'), /Worked for 6 min/);
    assert.equal(await page.locator('.hl-win .hl-hint').count(), 0, 'no line of small print under the box');
    // Leaving and coming back does not say it all again.
    await page.click('.hl-side >> text=Scout');
    await page.waitForSelector('.hl[data-view="pilot scout"]');
    await page.click('.hl-side >> text=Shipper');
    await settled();
    assert.equal((await lines()).length, 4);
    // A channel: people and Pilots in the same place, and a thread that opens beside it.
    await page.click('.hl-side >> text=general');
    await settled();
    assert.equal((await room()).trim(), 'general');
    assert.deepEqual(await page.locator('.hl-feed .hl-who').evaluateAll((els) => els.map((e) => e.lastChild.textContent.trim())), ['Dana', 'Shipper', 'Sam', 'Scout']);
    await page.click('.hl-replies');
    await page.waitForSelector('.hl[data-view="thread"]');
    assert.match(await page.innerText('.hl-thread'), /Deploy the pricing page/);
    assert.equal(await page.locator('.hl-thread li').count(), 4);
    // With full access the next run asks nothing: it deploys and says so on the receipt. Declining is typed in the other test's place.
    await page.locator('.hl-win .hl-foot input').fill('add a dark mode');
    await page.locator('.hl-win .hl-foot input').press('Enter');
    await page.waitForSelector('.hl-feed .nv-receipt');
    assert.equal(await page.locator('.hl-feed .nv-approval').count(), 0);
    assert.match((await lines()).at(-2), /In Nova that starts a real run/, 'it says what it can show here when asked for something else');
    assert.deepEqual((await page.locator('.hl-feed .nv-receipt dd').allTextContents()).map((t) => t.trim()).at(-1), 'Not asked');
    await page.click('.hl-side >> text=Mission Control');
    assert.equal(await page.locator('.hl-pane .hl-board').count(), 1);
    // A person: her Pilot asks Nova, and Nova says what it shared.
    await page.click('.hl-side >> text=Dana');
    await settled();
    assert.deepEqual((await page.locator('.hl-feed .hl-said').allTextContents()).map((t) => t.trim()), ['Dana’s Scout asked Nova', 'Shared 1 of 3 that matched. The threads stayed with you.']);
    // And back to Nova, by the arrow.
    await page.click('.hl-back');
    assert.equal((await room()).trim(), 'Nova');
    assert.equal(await page.locator('.hl-summary').count(), 1);
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
});

test('one person can still add a friend, and the friend’s Pilot talks to theirs', { skip }, async () => {
  const { page, close } = await open('/?demo');
  try {
    for (const then of ['team', 'jobs', 'brain', 'rules']) await say(page, '', then);
    await say(page, 'full access', 'done');
    await page.waitForSelector('.hl[data-view="pilot shipper"]');
    assert.deepEqual(await sideNames(page, 'People'), ['You', 'Add a friend']);
    await page.click('.hl-side >> text=Add a friend');
    await page.waitForSelector('.hl[data-view="person Dana"]');
    assert.deepEqual(await sideNames(page, 'People'), ['You', 'Dana']);
    await page.waitForFunction(() => document.querySelectorAll('.hl-feed .hl-said').length === 2);
  } finally {
    await close();
  }
});

test('left alone with motion allowed, Nova answers its own questions until the visitor takes over', { skip }, async () => {
  const { page, close } = await open('/?demo', { reducedMotion: 'no-preference' });
  try {
    assert.equal(await page.getAttribute('.hl', 'data-phase'), 'arrival');
    await page.waitForSelector('.hl[data-showing="true"]', { timeout: 15000 });
    await page.waitForSelector('.hl[data-phase="app"]', { timeout: 15000 });
    assert.equal((await page.locator('.hl-feed .nv-turn[data-from="you"] .nv-bub').first().innerText()).trim(), OFFERS.plans, 'it sent the answer it offers');
    // A key takes it over: from then on Nova waits.
    await answered(page, 'team');
    await page.locator('.hl-win .hl-foot input').pressSequentially('a');
    await page.waitForTimeout(5000);
    assert.equal(await page.getAttribute('.hl', 'data-step'), 'team', 'it waits for the visitor now');
    assert.equal(await page.getAttribute('.hl', 'data-showing'), 'false');
  } finally {
    await close();
  }
  // With motion reduced it waits: the check above can fail.
  const still = await open('/?demo');
  try {
    await still.page.waitForTimeout(1200);
    assert.equal(await still.page.getAttribute('.hl', 'data-phase'), 'arrival');
  } finally {
    await still.close();
  }
});

test('the four cards: any subscription on a dial, Pilots that talk to Pilots, the rest of your tools, and every device in step', { skip }, async () => {
  const { page, problems, close } = await open('/?demo');
  try {
    await bring(page, '#company', 20);
    const cards = page.locator('#company .mw-card');
    assert.deepEqual((await cards.locator('h3').allTextContents()).map((t) => t.trim()), ['Any subscription', 'Pilots talk to Pilots', 'Plug in the rest', 'Every device, in step']);
    // The dial: every tool and one place kept for the next; a press brings it to the top and the line says who runs on it.
    const tiles = page.locator('.mw-dial-tile');
    assert.deepEqual(await tiles.evaluateAll((bs) => bs.map((b) => b.getAttribute('aria-label'))), [...TOOLS.map((t) => t.name), 'The next one']);
    assert.equal(await page.locator('.mw-dial-tile[aria-pressed="true"]').count(), 1);
    for (const t of [TOOLS[4], TOOLS[0]]) {
      await page.click(`.mw-dial-tile[aria-label="${t.name}"]`);
      assert.equal(await page.getAttribute('.mw-dial-tile[aria-pressed="true"]', 'aria-label'), t.name);
      assert.equal((await cards.nth(0).locator('.mw-card-words p').innerText()).trim(), `${pilot(t.pilot).name} runs on ${t.name}, signed in by you.`);
    }
    await page.click('.mw-dial-tile[aria-label="The next one"]');
    assert.match(await cards.nth(0).locator('.mw-card-words p').innerText(), /And on the next one/);
    // Agent to agent: a friend's Pilot asks, yours answers, and the card says what was and was not shared.
    // The spoke stands between the hub and the tile at the top: it is never under a tile.
    await page.waitForFunction(() => document.querySelector('.mw-dial-spoke').dataset.turning === 'false' && document.querySelector('.mw-dial').getAnimations({ subtree: true }).every((x) => x.playState === 'finished'));
    const [spoke, top, hub] = await Promise.all(['.mw-dial-spoke', '.mw-dial-tile[aria-pressed="true"]', '.mw-dial-hub'].map((sel) => page.locator(sel).boundingBox()));
    const mid = (b) => ({ x: b.x + b.width / 2, y: b.y + b.height / 2 });
    assert.ok(spoke.y <= top.y + top.height && spoke.y >= top.y + top.height - 4 && spoke.y + spoke.height >= hub.y && spoke.y + spoke.height <= hub.y + 4, `the spoke ${JSON.stringify(spoke)} does not join the tile ${JSON.stringify(top)} to the hub ${JSON.stringify(hub)}`);
    assert.ok(Math.abs(mid(spoke).x - mid(hub).x) <= 1 && Math.abs(mid(top).x - mid(hub).x) <= 1, 'the hub, the spoke and the tile at the top stand on one line');
    // A ring is a property of the set: every tile, the pressed one too, is the same distance from the hub.
    const reach = await page.locator('.mw-dial-tile').evaluateAll((tiles) => {
      const at = (el) => ((r) => [r.x + r.width / 2, r.y + r.height / 2])(el.getBoundingClientRect());
      const [hx, hy] = at(document.querySelector('.mw-dial-hub'));
      return tiles.map((t) => Math.round(Math.hypot(at(t)[0] - hx, at(t)[1] - hy)));
    });
    assert.equal(reach.length, 8);
    assert.ok(Math.max(...reach) - Math.min(...reach) <= 1, `the tiles are not on one ring: ${reach}`);
    // Agent to agent: a friend's Pilot asks, yours answers, and the card says what was and was not shared.
    const said = page.locator('.mw-talk-lines li');
    assert.ok((await said.count()) >= 6, 'a conversation, not one question');
    assert.equal(await page.locator('.mw-talk-lines li[data-on="true"]').count(), await said.count(), 'with motion reduced the whole exchange is there');
    assert.deepEqual((await page.locator('.mw-talk-who b').allTextContents()).map((t) => t.trim()), ['Scout', 'Nova']);
    assert.match(await page.innerText('.mw-talk-lines'), /Shared 1 of 3/i);
    assert.deepEqual((await page.locator('.mw-topics button').allTextContents()).map((t) => t.trim()), ['Refunds', 'The launch', 'Payroll']);
    await page.click('.mw-topics >> text=Payroll');
    assert.match(await page.innerText('.mw-talk-lines'), /I can’t share that/);
    assert.match(await page.innerText('.mw-talk-lines'), /Shared 0 of 1/i, 'what is private is refused, and the card says so');
    // The rest: every plug, and what a Pilot did inside the one that is pressed.
    const plugs = page.locator('button.mw-plug');
    assert.deepEqual(await plugs.evaluateAll((bs) => bs.map((b) => b.getAttribute('aria-label'))), PLUGS.map((p) => p.name));
    // Each tool is shown the way it looks from inside: every kind of scene is on the wall, and each plays out in full.
    assert.deepEqual([...new Set(PLUGS.map((p) => p.scene.kind))].sort(), ['brain', 'deploy', 'mail', 'message', 'pull', 'rows', 'ticket']);
    for (const name of ['Gmail', 'Slack', 'Google Workspace', 'Linear', 'Vercel', 'Cloudflare']) assert.ok(PLUGS.some((p) => p.name === name), `${name} is on the wall`);
    for (let i = 0; i < PLUGS.length; i++) {
      await plugs.nth(i).click();
      const slip = (await page.innerText('.mw-slip')).replace(/\s+/g, ' ');
      for (const words of sceneWords(PLUGS[i].scene)) assert.ok(slip.includes(words), `${PLUGS[i].name}: “${words}” is not in “${slip}”`);
      assert.ok(slip.includes(`${pilot(PLUGS[i].pilot).name} ${PLUGS[i].did}`), `${PLUGS[i].name}: who did what`);
    }
    // The draft in Gmail goes nowhere until it is sent by a person.
    await page.click('button.mw-plug[aria-label="Gmail"]');
    await page.click('.mw-slip >> text=Send');
    assert.match(await page.innerText('.mw-slip .mark'), /Sent, OK’d by you/);
    // One decision, both devices.
    assert.equal(await page.locator('.mw-devices .btn').count(), 2);
    for (const ask of await page.locator('.mw-screen-ask > span').allTextContents()) assert.equal(ask.trim(), 'Deploy the pricing page?', 'each device says what is being asked');
    const phone = await page.locator('.mw-phone .btn').boundingBox();
    assert.ok(phone.width >= 88 && phone.height >= 32, `the button on the phone is big enough to press: ${JSON.stringify(phone)}`);
    await page.click('.mw-phone button');
    assert.equal(await page.locator('.mw-devices .mark').count(), 2, 'approved on the phone, shown on the laptop too');
    assert.equal((await cards.nth(3).locator('.mw-card-words p').innerText()).trim(), 'Approved on your phone. Your laptop shows it too.');
    await page.click('.mw-laptop button');
    assert.equal(await page.locator('.mw-devices .btn').count(), 2);
    await page.click('.mw-laptop button');
    assert.equal((await cards.nth(3).locator('.mw-card-words p').innerText()).trim(), 'Approved on your laptop. Your phone shows it too.');
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
});

test('the company brain is a search that works: it arrives with a question asked, cites where each answer came from, and says nothing when it has no source', { skip }, async () => {
  const { page, problems, close } = await open('/?demo');
  try {
    await bring(page, '.mw-brain', 80);
    const input = page.locator('.mw-ask-box input');
    assert.equal(await input.inputValue(), ASKS[0]);
    assert.equal(await page.locator('.mw-sources li').count(), BRAIN_SOURCES.length);
    assert.ok((await page.locator('.mw-hit').count()) > 0);
    assert.ok((await page.locator('.mw-hit-text mark').count()) > 0, 'the words that matched are marked');
    assert.ok((await page.locator('.mw-sources li[data-lit="true"]').count()) > 0, 'the sources an answer came from light up');
    for (const foot of await page.locator('.mw-hit footer > span:last-child').allTextContents()) assert.match(foot, /.+, .+, .+/, 'a place, a person and a date');
    // A question can be picked instead of typed, and the best passage comes back as the answer.
    assert.deepEqual((await page.locator('.mw-asks button').allTextContents()).map((t) => t.trim()), [...ASKS]);
    await page.click(`.mw-asks >> text=${ASKS[2]}`);
    assert.equal(await input.inputValue(), ASKS[2]);
    assert.match(await page.innerText('.mw-hit-top .mw-hit-text'), /Sam/);
    // The search is laid out in the thread before the answer: what was read, and what the words found.
    assert.match(await page.innerText('.mw-trace'), /Read \d+ documents/);
    assert.match(await page.innerText('.mw-trace'), /\d+ by words/);
    // Asked from a friend's Pilot's seat, what is marked finance is not given, and the page says so.
    await page.click(`.mw-asks >> text=${ASKS[3]}`);
    assert.match(await page.innerText('.mw-hit-top .mw-hit-text'), /runway/i);
    assert.equal(await page.locator('.mw-wall').count(), 0);
    await page.click('.mw-seat >> text=Dana’s Scout');
    assert.match(await page.innerText('.mw-wall'), /marked finance\. Dana’s Scout is not given it/);
    assert.doesNotMatch(await page.innerText('.mw-hits'), /months of runway|runway is/i, 'the passage itself is not shown');
    await page.click('.mw-seat >> text=You');
    assert.equal(await page.locator('.mw-wall').count(), 0);
    await input.fill('safari checkout');
    assert.match(await page.locator('.mw-hit-text').first().innerText(), /Apple Pay sheet/, 'the checkout fix on Safari');
    await input.fill('purple elephants on the moon');
    assert.equal(await page.locator('.mw-hit').count(), 0);
    assert.match(await page.innerText('.mw-none'), /won’t guess/);
    assert.equal(await page.locator('.mw-sources li[data-lit="true"]').count(), 0);
    // Enter in this box is this box's own: it does not answer Nova at the top of the page.
    await input.press('Enter');
    assert.equal(await page.getAttribute('.hl', 'data-phase'), 'arrival');
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
});

test('the page ends on what stays yours and one way in', { skip }, async () => {
  const { page, close } = await open('/?demo');
  try {
    assert.deepEqual((await page.locator('.mw-yours b').allTextContents()).map((t) => t.trim()), ['Your own sign-in', 'On your computer', 'Sealed end to end', 'One click to join']);
    assert.doesNotMatch(await page.innerText('#yours'), /no nova account|nothing to sign up/i, 'the page does not say there is no account');
    assert.equal(await page.getAttribute('.mw-closing a.btn', 'href'), '/install');
    // The word nova is said in the greeting and signed in the footer. The close does not say it a third time.
    assert.equal(await page.locator('.mw-closing .wordmark, .mw-closing .wordmark-live').count(), 0);
    assert.equal(await page.locator('.mw-footer .wordmark').count(), 1);
    assert.deepEqual((await page.locator('.mw-nav-links a').evaluateAll((as) => as.map((a) => a.getAttribute('href')))), ['#company', '#brain', '#compare']);
    // The top bar's end: GitHub by its mark, then the two ways in, both to /install.
    assert.deepEqual(await page.locator('.mw-nav-end a').evaluateAll((as) => as.map((a) => a.getAttribute('href'))), [REPO, '/install', '/install']);
    assert.equal(await page.getAttribute('.mw-nav-gh', 'aria-label'), 'Nova on GitHub');
    assert.equal(await page.locator('.mw-nav-gh .gh-mark').count(), 1);
    // The top bar: nothing behind it at the top; once the page moves, what passes under it is blurred. No shadow.
    const band = () => page.evaluate(() => { const b = getComputedStyle(document.querySelector('.mw-nav'), '::before'); return [b.opacity, b.backdropFilter, b.boxShadow]; });
    assert.equal((await band())[0], '0');
    await bring(page, '#brain', 0);
    await page.waitForFunction(() => getComputedStyle(document.querySelector('.mw-nav'), '::before').opacity === '1');
    assert.match((await band())[1], /blur\(/);
    assert.equal((await band())[2], 'none');
    assert.equal(await page.locator('.mw-pill').count(), 0, 'no tags over the sections');
    // The close: six stand on the hills in grey; pressing one hires it and it says what it does.
    const recruits = page.locator('.mw-recruit-row button');
    assert.equal(await recruits.count(), 6);
    assert.equal(await page.locator('.mw-recruit-row button[aria-pressed="true"]').count(), 0, 'nobody is hired before you pick');
    await bring(page, '.mw-recruit', 80);
    await recruits.nth(1).click();
    assert.equal(await recruits.nth(1).getAttribute('aria-pressed'), 'true');
    assert.match(await page.innerText('.mw-recruit-says'), new RegExp(`^${pilot('scout').name} ${pilot('scout').does}`));
    await recruits.nth(1).click();
    assert.equal(await recruits.nth(1).getAttribute('aria-pressed'), 'false', 'a hire can be undone');
    // The footer: the name and three links, the company is not shown twice. It credits nobody's software.
    assert.equal(await page.locator('.mw-footer .pilot').count(), 0);
    assert.deepEqual(await page.locator('.mw-footer-links a').evaluateAll((as) => as.map((a) => a.getAttribute('href'))), ['/install', '/join', REPO]);
    assert.equal(await page.locator('.mw-footer-links a[href="' + REPO + '"] .gh-mark').count(), 1, 'the footer shows GitHub by its mark and name');
    assert.doesNotMatch(await page.innerText('.mw-footer'), /open-bot-avatar|drawn/i);
    assert.match(await page.innerText('.mw-footer'), /logos belong to their owners/);
  } finally {
    await close();
  }
});

test('the comparison is a chart of marks against kinds of tool, each with the products it means, and a line opens its sentence', { skip }, async () => {
  const { page, problems, close } = await open('/?demo');
  try {
    await bring(page, '.cmp', 100);
    const rows = page.locator('.cmp-row:not(.cmp-head)');
    assert.equal(await rows.count(), ROWS.length);
    assert.deepEqual((await page.locator('.cmp-head .cmp-kind').allTextContents()).map((t) => t.trim()), COLUMNS.map((c) => c.name));
    // Every kind that is not Nova says which products it means, so a mark can be checked against something.
    assert.deepEqual((await page.locator('.cmp-head .cmp-like').allTextContents()).map((t) => t.trim()), COLUMNS.filter((c) => c.key !== 'nova').map((c) => c.like));
    for (const c of COLUMNS.filter((x) => x.key !== 'nova')) assert.ok(c.like.split(', ').length >= 3, `${c.name} names three products`);
    const marks = await rows.evaluateAll((rs) => rs.map((r) => [...r.querySelectorAll('.cmp-cell .tick')].map((t) => t.getAttribute('aria-label'))));
    assert.deepEqual(marks, ROWS.map((r) => COLUMNS.map((c) => ({ yes: 'Yes', part: 'In part', no: 'No' })[r[c.key]])), 'every cell says its mark out loud');
    assert.ok(marks.every((m) => m.at(-1) === 'Yes'), 'Nova is the last column');
    assert.ok(marks.some((m) => m.slice(0, -1).includes('Yes')), 'the others get the marks they have earned');
    assert.ok(marks.some((m) => m.slice(0, -1).every((x) => x !== 'Yes')), 'and Nova is alone on some lines');
    assert.equal(await page.locator('.cmp-key, .cmp-total').count(), 0, 'no legend and no tally: the marks and the column names say it');
    assert.equal(await page.locator('.cmp-more:visible').count(), 0, 'sentences stay behind their plus');
    for (const i of [0, 3]) {
      await rows.nth(i).locator('.cmp-toggle').click();
      assert.deepEqual(await page.locator('.cmp-more:visible').allTextContents(), [ROWS[i].more], 'one line open at a time');
    }
    await rows.nth(3).locator('.cmp-toggle').click();
    assert.equal(await page.locator('.cmp-more:visible').count(), 0);
    assert.deepEqual(problems, []);
  } finally {
    await close();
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

test('on a phone nothing is cut off at the edge and nothing scrolls sideways, closed or with everything open', { skip }, async () => {
  for (const width of [320, 390]) {
    const { page, close } = await open('/?demo', { width, height: 800 });
    try {
      assert.deepEqual(await sideways(page), [], `at ${width}`);
      // Open what opens: a tool on the dial, a plug, a decision on the phone, one line of the chart, then the app itself with a team in it.
      for (const press of ['.mw-dial-tile >> nth=4', 'button.mw-plug >> nth=9', '.mw-phone button', '.cmp-toggle >> nth=3']) await page.click(press);
      await page.fill('.hl-arrival input', 'Cursor');
      await page.press('.hl-arrival input', 'Enter');
      await answered(page, 'team');
      await say(page, 'a team of 5', 'jobs');
      assert.deepEqual(await sideways(page), [], `at ${width}, with everything open`);
      // The check does see a card that is too wide.
      await page.evaluate(() => {
        const wide = document.createElement('div');
        wide.className = 'planted';
        wide.style.cssText = 'width:700px;height:10px';
        document.querySelector('#company').appendChild(wide);
      });
      assert.deepEqual(await sideways(page), ['cut off: div.planted']);
    } finally {
      await close();
    }
  }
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
  for (const route of ['/', '/?demo', '/install', `/join#${CODE}`, '/join#nope']) {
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

test('the cards and the close stand on the page’s own hills: day in light, night in dark', { skip }, async () => {
  const grounds = {};
  for (const colorScheme of ['light', 'dark']) {
    const { page, close } = await open('/?demo', { colorScheme });
    try {
      grounds[colorScheme] = await page.evaluate(() => [...document.querySelectorAll('.mw-card, .mw-closing')].map((el) => getComputedStyle(el).backgroundColor));
      assert.equal(await page.locator('.nv-night').count(), 0, 'nothing on the page is pinned to the night');
    } finally {
      await close();
    }
  }
  assert.deepEqual([...new Set(grounds.light)], ['rgb(191, 225, 255)'], 'in light, all five are on the day sky');
  // The night is the book's (tokens.json night, #141414 since the book joined night and ink), not the site's old #0c0c0c.
  assert.deepEqual([...new Set(grounds.dark)], ['rgb(20, 20, 20)'], 'in dark, all five are on the night');
  assert.equal(grounds.light.length, 5);
});

test('nothing a visitor has to read is clipped or broken: the brain’s question on a phone, a line of the chart on a desktop', { skip }, async () => {
  for (const width of [390, 360, 320]) {
    const { page, close } = await open('/?demo', { width, height: 844 });
    try {
      await page.waitForSelector('.mw-ask-box input');
      for (const q of ASKS) {
        await page.click(`.mw-asks >> text=${q}`);
        const [has, needs] = await page.locator('.mw-ask-box input').evaluate((el) => [el.clientWidth, el.scrollWidth]);
        assert.ok(needs <= has, `at ${width} wide “${q}” needs ${needs} px and the box shows ${has}`);
      }
    } finally {
      await close();
    }
  }
  for (const width of [1280, 1440]) {
    const { page, close } = await open('/?demo', { width, height: 900 });
    try {
      await page.waitForSelector('.cmp-toggle');
      const tall = await page.locator('.cmp-toggle').evaluateAll((els) => els.filter((el) => el.getBoundingClientRect().height > 40).map((el) => el.textContent.trim()));
      assert.deepEqual(tall, [], `at ${width} wide these lines of the chart break in two`);
    } finally {
      await close();
    }
  }
});

test('the page starts in its own mode and fetches one sky: the night’s in dark, the small one on a phone', { skip }, async () => {
  const wants = [
    [{ colorScheme: 'light' }, 'sky-day.jpg'],
    [{ colorScheme: 'dark' }, 'sky-night.jpg'],
    [{ colorScheme: 'light', width: 390, height: 844 }, 'sky-day-s.jpg'],
    [{ colorScheme: 'dark', width: 390, height: 844 }, 'sky-night-s.jpg'],
  ];
  for (const [opts, want] of wants) {
    const ctx = await browser.newContext({ viewport: { width: opts.width ?? 1280, height: opts.height ?? 800 }, reducedMotion: 'reduce', colorScheme: opts.colorScheme });
    const page = await ctx.newPage();
    const skies = [];
    page.on('request', (r) => /\/brand\/sky-/.test(r.url()) && skies.push(r.url().split('/').pop()));
    // The mode is on the page before any stylesheet or script of ours has arrived.
    await page.route(/\/assets\//, (r) => r.abort());
    await page.goto(`${site.origin}/?demo`, { waitUntil: 'domcontentloaded' });
    assert.equal(await page.getAttribute('html', 'data-mode'), opts.colorScheme);
    assert.equal(await page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor), opts.colorScheme === 'dark' ? 'rgb(20, 20, 20)' : 'rgb(191, 225, 255)');
    await page.unroute(/\/assets\//);
    await page.goto(`${site.origin}/?demo`, { waitUntil: 'networkidle' });
    assert.deepEqual([...new Set(skies)], [want], JSON.stringify(opts));
    await ctx.close();
  }
});

test('the sections under the talk arrive after it, and an address that names one still lands on it', { skip }, async () => {
  const { page, close } = await open('/#brain');
  try {
    await page.waitForSelector('#brain');
    await page.waitForFunction(() => Math.abs(document.querySelector('#brain').getBoundingClientRect().top) < 120);
    assert.equal(await page.locator('main > section').count(), 6, 'the talk and the five sections under it');
    assert.equal(await page.locator('.mw-footer').count(), 1);
    // The first screen does not carry the sections' code.
    const html = await (await fetch(`${site.origin}/`)).text();
    assert.ok(!/Rest-[\w-]+\.js/.test(html), 'the sections are not asked for by the page itself');
  } finally {
    await close();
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

test('with motion reduced the page rests: nothing loops and nothing turns by itself', { skip }, async () => {
  const top = (page) => page.getAttribute('.mw-dial-tile[aria-pressed="true"]', 'aria-label');
  const { page, close } = await open('/?demo');
  try {
    await bring(page, '#company', 20);
    const before = await top(page);
    await page.waitForTimeout(3200);
    assert.equal(await top(page), before, 'the dial holds still');
    const running = await page.evaluate(() => document.getAnimations().filter((a) => a.playState === 'running' && a.effect?.getComputedTiming().iterations === Infinity).length);
    assert.equal(running, 0, 'no animation loops under reduced motion');
  } finally {
    await close();
  }
  // With motion allowed the same dial does turn, so the check above can fail.
  const moving = await open('/?demo', { reducedMotion: 'no-preference' });
  try {
    await bring(moving.page, '#company', 20);
    const before = await top(moving.page);
    await moving.page.waitForFunction((was) => document.querySelector('.mw-dial-tile[aria-pressed="true"]')?.getAttribute('aria-label') !== was, before, { timeout: 8000 });
  } finally {
    await moving.close();
  }
});

test('the page has one mode: the switch in the footer turns the greeting’s nova too', { skip }, async () => {
  const { page, problems, close } = await open('/?demo', { colorScheme: 'dark' });
  try {
    const look = () => page.evaluate(() => ({ mode: document.documentElement.dataset.mode, nova: getComputedStyle(document.querySelector('.hl-name')).color }));
    assert.deepEqual(await look(), { mode: 'dark', nova: 'rgb(245, 245, 245)' }, 'by night nova is set in paper');
    await page.click('.mw-footer-links .nv-tool');
    await page.waitForFunction(() => document.documentElement.dataset.mode === 'light');
    await page.waitForTimeout(300);
    assert.deepEqual(await look(), { mode: 'light', nova: 'rgb(20, 20, 20)' }, 'by day nova is set in ink, whichever switch was pressed');
    await page.click('.mw-footer-links .nv-tool');
    await page.waitForFunction(() => document.documentElement.dataset.mode === 'dark');
    await page.waitForFunction(() => getComputedStyle(document.querySelector('.hl-name')).color === 'rgb(245, 245, 245)', null, { timeout: 3000 });
    assert.deepEqual(problems, []);
  } finally {
    await close();
  }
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
    await page.waitForFunction(() => getComputedStyle(document.querySelector('#workspace .window')).backgroundColor === 'rgb(20, 20, 20)');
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
    assert.ok(!await blue());
    const bounds = await hero.boundingBox();
    await page.mouse.move(bounds.x + bounds.width * .74, bounds.y + bounds.height * .26);
    await page.waitForTimeout(350);
    assert.ok(await blue());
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
    const tinted = () => canvas.evaluate(el => {
      const pixels = el.getContext('2d').getImageData(0, 0, el.width, el.height).data;
      let blue = 0, ink = 0;
      for (let i = 0; i < pixels.length; i += 4) {
        if (pixels[i + 3] > 64) ink++;
        if (pixels[i + 2] - pixels[i] > 35) blue++;
      }
      return { blue, coverage: ink / (pixels.length / 4) };
    });
    const still = await tinted();
    assert.ok(still.coverage > .1 && still.coverage < .48);
    assert.equal(still.blue, 0);
    await canvas.hover({position: {x: 24, y: 55}});
    await page.waitForTimeout(250);
    assert.ok((await tinted()).blue > 40);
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
