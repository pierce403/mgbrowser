import { constants } from 'node:fs';
import { access, stat } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('../../', import.meta.url));

export async function resolveExecutable(env = process.env, root = repo) {
  const explicit = env.MGBROWSER_BIN;
  const candidates = explicit === undefined ? [
    join(root, 'tmp/release/mgbrowser-linux-x86_64/mgbrowser'),
    join(root, 'target/release/mgbrowser'),
    join(root, 'target/debug/mgbrowser'),
  ] : [explicit];
  for (const candidate of candidates) {
    const file = resolve(candidate);
    try {
      if (!(await stat(file)).isFile()) continue;
      await access(file, constants.X_OK);
      return file;
    } catch {
      // Only try another build when the caller left MGBROWSER_BIN unset.
    }
  }
  if (explicit !== undefined) throw new Error('MGBROWSER_BIN must name an executable file');
  throw new Error('Could not find an executable mgbrowser binary (set MGBROWSER_BIN or build release)');
}

export function clientOutcome(report, exitCode) {
  if (report.passed === false || (report.passed === true && exitCode === 0)) {
    return { ...report, exitCode };
  }
  return {
    ...report, passed: false, exitCode, failedStage: 'client exit',
    error: `Expected a passing report and zero exit status, got exit status ${exitCode}`,
  };
}

// Keep the executed browser arguments and recorded scripting policy together.
export function browserConfiguration(fixture) {
  return {
    args: ['--remote-debugging-port=0', '--no-auto-update', '--disable-scripts', fixture],
    scriptsEnabled: false,
  };
}
