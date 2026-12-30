// End-to-end verification of unmodified Playwright 1.58.2 `chromium.launch({ executablePath })`
// over `--remote-debugging-pipe` + `--headless` + `--no-startup-window`, including locators,
// form submission, screenshots, `Browser.setDownloadBehavior` downloads, and `Browser.close`.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { resolveExecutable } from './configuration.mjs';
import { chromium } from 'playwright-core';

const clientVersion = '1.58.2';
const query = 'playwright launch pipe café';
const downloadPayload = 'mgbrowser launch download payload\n';

function escapeHtml(text) {
  return text.replace(/[&<>"]/g, ch => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[ch]));
}

test('chromium.launch drives mgbrowser over --remote-debugging-pipe with locators, screenshot, and downloads', async () => {
  const installed = JSON.parse(await readFile(new URL('node_modules/playwright-core/package.json', import.meta.url), 'utf8'));
  assert.equal(installed.version, clientVersion);
  const executablePath = await resolveExecutable();

  const server = createServer((req, res) => {
    const url = new URL(req.url ?? '/', 'http://127.0.0.1');
    if (url.pathname === '/') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html><meta charset="utf-8"><title>Mg Launch Fixture</title>
        <form action="/result" method="get">
          <input id="query" name="q" value="">
          <button id="submit" type="submit">Go</button>
        </form>`);
      return;
    }
    if (url.pathname === '/result') {
      const received = escapeHtml(url.searchParams.get('q') ?? '');
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html><meta charset="utf-8"><title>Mg Launch Result</title>
        <p id="received">${received}</p>
        <p><a id="download-link" href="/artifact.txt" download="launch-artifact.txt">Download artifact</a></p>`);
      return;
    }
    if (url.pathname === '/artifact.txt') {
      res.writeHead(200, {
        'content-type': 'text/plain; charset=utf-8',
        'content-disposition': 'attachment; filename="launch-artifact.txt"',
      });
      res.end(downloadPayload);
      return;
    }
    res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
    res.end('not found');
  });

  await new Promise((resolveListen, rejectListen) => {
    server.once('error', rejectListen);
    server.listen(0, '127.0.0.1', resolveListen);
  });

  const address = server.address();
  const baseUrl = `http://127.0.0.1:${address.port}/`;
  let browser;
  try {
    browser = await chromium.launch({
      executablePath,
      headless: true,
      timeout: 15000,
    });
    assert.equal(browser.contexts().length, 0);

    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    page.setDefaultNavigationTimeout(10000);

    const response = await page.goto(baseUrl, { waitUntil: 'load' });
    assert.equal(response?.status(), 200);
    assert.equal(await page.title(), 'Mg Launch Fixture');

    await page.locator('#query').fill(query);
    await Promise.all([
      page.waitForURL(u => u.pathname === '/result' && u.searchParams.get('q') === query),
      page.locator('#submit').click(),
    ]);
    assert.equal(await page.title(), 'Mg Launch Result');
    assert.equal(await page.locator('#received').textContent(), query);

    const png = await page.screenshot();
    assert.deepEqual([...png.subarray(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
    assert.ok(png.readUInt32BE(16) > 0 && png.readUInt32BE(20) > 0);

    const [download] = await Promise.all([
      page.waitForEvent('download'),
      page.locator('#download-link').click(),
    ]);
    assert.equal(download.suggestedFilename(), 'launch-artifact.txt');
    const savedPath = await download.path();
    assert.ok(savedPath, 'download.path() must resolve under allowAndName');
    assert.equal(await readFile(savedPath, 'utf8'), downloadPayload);

    await page.close();
    await browser.close();
    browser = undefined;
  } finally {
    await browser?.close().catch(() => {});
    await new Promise(resolveClose => server.close(resolveClose));
  }
});

test('desktop viewport overrides keep the first surface until an explicit clear', async () => {
  const browser = await chromium.launch({
    executablePath: await resolveExecutable(),
    headless: true,
    timeout: 15000,
  });
  try {
    const context = await browser.newContext({ viewport: null });
    const page = await context.newPage();
    const session = await context.newCDPSession(page);
    const set = 'Emulation.setDeviceMetricsOverride';
    const clear = 'Emulation.clearDeviceMetricsOverride';
    const viewport = async () => {
      const { cssLayoutViewport: view } = await session.send('Page.getLayoutMetrics');
      const { data } = await session.send('Page.captureScreenshot', { format: 'png' });
      const png = Buffer.from(data, 'base64');
      assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [view.clientWidth, view.clientHeight]);
      const inner = await page.evaluate(() => [window.innerWidth, window.innerHeight]);
      assert.deepEqual(inner, [view.clientWidth, view.clientHeight]);
      return [view.clientWidth, view.clientHeight];
    };
    const initial = await viewport();
    assert.deepEqual(initial, [1280, 720]);
    await page.setViewportSize({ width: 1280, height: 800 });
    assert.deepEqual(await viewport(), [1280, 800]);
    await page.setViewportSize({ width: 1024, height: 768 });
    assert.deepEqual(await viewport(), [1024, 768]);
    const screenshot = await page.screenshot();
    assert.deepEqual([screenshot.readUInt32BE(16), screenshot.readUInt32BE(20)], [1024, 768]);
    const sibling = await context.newPage();
    const other = await context.newCDPSession(sibling);
    const { cssLayoutViewport: siblingView } = await other.send('Page.getLayoutMetrics');
    assert.deepEqual([siblingView.clientWidth, siblingView.clientHeight], initial);
    await other.send(clear);
    await sibling.close();
    const valid = { width: 800, height: 600 };
    for (const fields of [
      { width: 359 }, { width: 2401 }, { height: 10 }, { height: 1801 },
      { height: -1 }, { width: 420.5 }, { width: '600' }, { height: null },
      { mobile: true }, { mobile: 0 }, { deviceScaleFactor: 2 },
      { screenHeight: 768 }, { screenWidth: 1024 }, { screenOrientation: {} },
      { dontSetVisibleSize: true }, { extra: true },
    ]) {
      await assert.rejects(session.send(set, { ...valid, ...fields }), /Protocol error/);
    }
    await assert.rejects(session.send(set, { height: 400 }), /Protocol error/);
    await assert.rejects(session.send(clear, { extra: true }), /Protocol error/);
    assert.deepEqual(await viewport(), [1024, 768]);
    await session.send(set, { width: 0, height: 600 });
    assert.deepEqual(await viewport(), [1280, 600]);
    await session.send(set, { width: 800, height: 0 });
    assert.deepEqual(await viewport(), [800, 720]);
    await session.send(clear);
    assert.deepEqual(await viewport(), initial);
    await session.send(clear);
    assert.deepEqual(await viewport(), initial);
    await session.send(set, valid);
    await session.send(set, { width: 0, height: 0 });
    assert.deepEqual(await viewport(), initial);
  } finally {
    await browser.close();
  }
});

test('allowAndName reports cancellation when no download directory exists', { timeout: 30000 }, async () => {
  const server = createServer((_req, res) => {
    res.writeHead(200, {
      'content-type': 'text/plain',
      'content-disposition': 'attachment; filename="sample.txt"',
    });
    res.end(downloadPayload);
  });
  let browser;
  let timer;
  try {
    await new Promise((resolve, reject) => {
      server.once('error', reject);
      server.listen(0, '127.0.0.1', resolve);
    });
    browser = await chromium.launch({
      executablePath: await resolveExecutable(),
      headless: true,
      timeout: 15000,
      // Omit HOME, XDG_DOWNLOAD_DIR and MGBROWSER_DOWNLOAD_DIR.
      env: { PATH: process.env.PATH, MGBROWSER_NO_AUTO_UPDATE: '1' },
    });
    // A missing terminal event can leave download.failure() pending.
    // Bound the whole exchange so the browser and server still close.
    const deadline = new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error('Download cancellation timed out')), 10000);
    });
    async function checkCancellation() {
      const page = await browser.newPage();
      page.setDefaultTimeout(5000);
      const session = await browser.newBrowserCDPSession();
      await session.send('Browser.setDownloadBehavior', { behavior: 'allowAndName', eventsEnabled: true });
      const target = await page.context().newCDPSession(page);
      const url = `http://127.0.0.1:${server.address().port}/file`;
      const [download] = await Promise.all([
        page.waitForEvent('download'),
        target.send('Page.navigate', { url }),
      ]);
      assert.equal(download.suggestedFilename(), 'sample.txt');
      assert.equal(await download.failure(), 'canceled');
    }
    await Promise.race([checkCancellation(), deadline]);
  } finally {
    clearTimeout(timer);
    await browser?.close().catch(() => {});
    await new Promise(resolve => server.close(resolve));
  }
});

test('keyboard replacement at the UTF-8 limit excludes only the selected bytes', { timeout: 30000 }, async () => {
  const executablePath = await resolveExecutable();
  const other = 'b'.repeat(8191);
  let initial, submitted;
  const server = createServer(async (req, res) => {
    res.setHeader('content-type', 'text/html; charset=utf-8');
    if (req.url === '/') {
      res.end('<!doctype html><form method="post" action="/read">' +
        '<input id="q" name="q" value="' + escapeHtml(initial) + '">' +
        '<input id="other" name="other" value="' + other + '"><button>Send</button></form>');
    } else if (req.method === 'POST' && req.url === '/read') {
      let body = '';
      for await (const chunk of req) body += chunk;
      submitted = new URLSearchParams(body);
      res.end('<title>Received</title>');
    } else {
      res.writeHead(404).end();
    }
  });
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  let browser;
  try {
    browser = await chromium.launch({ executablePath, headless: true, timeout: 15000 });
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    const url = 'http://127.0.0.1:' + server.address().port + '/';
    async function submit(expected) {
      submitted = undefined;
      await Promise.all([
        page.waitForURL(u => u.pathname === '/read'),
        page.keyboard.press('Enter'),
      ]);
      assert.equal(submitted.get('q'), expected);
      assert.equal(submitted.get('other'), other);
    }
    for (const [start, before, after] of [
      [false, 'é', 'α'], [true, 'é', 'α'], [false, '🙂', '🙃'], [true, 'X', 'Y'],
    ]) {
      const rest = 'x'.repeat(8191 - Buffer.byteLength(before));
      const value = text => start ? text + rest : rest + text;
      initial = value(before);
      await page.goto(url);
      await page.keyboard.press('Tab');
      await page.keyboard.press(start ? 'Home' : 'End');
      await page.keyboard.press(start ? 'Shift+ArrowRight' : 'Shift+ArrowLeft');
      // A rejected edit must also leave the selection untouched.
      await assert.rejects(page.keyboard.insertText(after + '!'), /8191/);
      await assert.rejects(page.keyboard.insertText('\x01'), /8191/);
      await page.keyboard.insertText(after);
      await submit(value(after));
    }

    // Moving focus to a second field discards the old range even if
    // no new frame has been drawn. Focusing the same field keeps it.
    const cdp = await page.context().newCDPSession(page);
    initial = 'x'.repeat(8189) + 'é';
    for (const action of ['switch', 'switch and repaint', 'stay']) {
      await page.goto(url);
      const { root } = await cdp.send('DOM.getDocument', { depth: 0 });
      const query = selector => cdp.send('DOM.querySelector', { nodeId: root.nodeId, selector });
      const first = await query('#q');
      const second = await query('#other');
      await cdp.send('DOM.focus', first);
      await page.keyboard.press('End');
      await page.keyboard.press('Shift+ArrowLeft');
      if (action !== 'stay') {
        await cdp.send('DOM.focus', second);
        if (action === 'switch and repaint') await cdp.send('Page.captureScreenshot');
        await assert.rejects(page.keyboard.insertText('α'), /8191/);
      }
      await cdp.send('DOM.focus', first);
      if (action === 'stay') {
        await page.keyboard.insertText('α');
        await submit(initial.slice(0, -1) + 'α');
      } else {
        await assert.rejects(page.keyboard.insertText('α'), /8191/);
        await submit(initial);
      }
    }
    await cdp.detach();
  } finally {
    await browser?.close();
    server.close();
  }
});

test('single Unicode key values do not trigger named editing commands', { timeout: 30000 }, async () => {
  const executablePath = await resolveExecutable();
  const submissions = [];
  const server = createServer((req, res) => {
    const url = new URL(req.url, 'http://127.0.0.1');
    res.setHeader('Content-Type', 'text/html; charset=utf-8');
    if (url.pathname === '/') {
      res.end('<!doctype html><form action="/read"><input name=q><button>Send</button></form>');
    } else if (url.pathname === '/read') {
      submissions.push(url.searchParams.get('q'));
      res.end('<title>Received</title>');
    } else {
      res.writeHead(404).end();
    }
  });
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  let browser;
  try {
    browser = await chromium.launch({ executablePath, headless: true, timeout: 15000 });
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    await page.goto('http://127.0.0.1:' + server.address().port + '/');
    await page.keyboard.press('Tab');
    await page.keyboard.insertText('a');
    const cdp = await page.context().newCDPSession(page);
    const send = (type, key, text) => cdp.send('Input.dispatchKeyEvent', { type, key, text });
    await send('rawKeyDown', '（'); // U+FF08 overlaps Backspace.
    await send('char', '（', '（');
    await send('keyUp', '（');
    await send('keyDown', '🙂');
    await send('keyDown', '𐐷', 'z');
    await send('keyDown', '🙂', '');
    await assert.rejects(send('keyDown', '🙂', '\x01'), /8191/);
    await assert.rejects(send('keyDown', '🙂', 'x'.repeat(8192)), /8191/);
    await send('keyDown', '－'); // U+FF0D overlaps Enter.
    await page.keyboard.insertText('!');
    await Promise.all([
      page.waitForURL(u => u.pathname === '/read'),
      page.keyboard.press('Enter'),
    ]);
    assert.deepEqual(submissions, ['a（🙂z－!']);
  } finally {
    await browser?.close();
    server.close();
  }
});
