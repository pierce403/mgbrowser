import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdir, mkdtemp, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { browserConfiguration, clientOutcome, resolveExecutable } from './configuration.mjs';

test('the ordinary-client fixture explicitly disables page scripts and updates', () => {
  const fixture = 'http://127.0.0.1:43210/';
  const configuration = browserConfiguration(fixture);
  assert.deepEqual(configuration.args, [
    '--remote-debugging-port=0', '--no-auto-update', '--disable-scripts', fixture,
  ]);
  assert.equal(configuration.scriptsEnabled, false);
  assert.equal(configuration.args.includes('--enable-scripts'), false);
});

test('each browser gets independent arguments with its actual fixture URL', () => {
  const first = browserConfiguration('http://127.0.0.1:43210/');
  first.args.pop();
  const second = browserConfiguration('http://127.0.0.1:43211/');
  assert.equal(second.args.at(-1), 'http://127.0.0.1:43211/');
  assert.equal(second.args.length, 4);
});

test('an explicit launch binary cannot silently select a different build', async t => {
  const root = await mkdtemp(resolve(tmpdir(), 'mgbrowser launch '));
  t.after(() => rm(root, { recursive: true, force: true }));
  const builds = ['target/debug', 'target/release', 'tmp/release/mgbrowser-linux-x86_64']
    .map(folder => join(root, folder, 'mgbrowser'));
  await assert.rejects(resolveExecutable({}, root), /Could not find/);
  for (const file of builds) {
    await mkdir(dirname(file), { recursive: true });
    // Use an existing executable even when TMPDIR is mounted noexec.
    await symlink(process.execPath, file);
    assert.equal(await resolveExecutable({}, root), file);
  }
  const requested = builds[0];
  assert.equal(await resolveExecutable({ MGBROWSER_BIN: requested }, root), requested);
  const regular = join(root, 'data');
  await writeFile(regular, '', { mode: 0o600 });
  for (const path of [regular, root, '', join(root, 'missing')]) {
    await assert.rejects(resolveExecutable({ MGBROWSER_BIN: path }, root), /MGBROWSER_BIN/);
  }
});

test('a passing client report also requires a successful process exit', () => {
  const success = { passed: true };
  assert.deepEqual(clientOutcome(success, 0), { passed: true, exitCode: 0 });
  const failed = { passed: false, failedStage: 'navigation', error: 'timeout' };
  for (const code of [0, 1]) {
    assert.deepEqual(clientOutcome(failed, code), { ...failed, exitCode: code });
  }
  const late = clientOutcome(success, 19);
  assert.equal(late.passed, false);
  assert.equal(late.exitCode, 19);
  assert.equal(late.failedStage, 'client exit');
  assert.deepEqual(success, { passed: true });
});
