import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs, { chmod, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { isProcessTerminated, runCommand } from './gate-process.mjs';
import { assertPackageBinaries, missingPackageBinaries } from './verify-installed-package.mjs';
import { missingUiTools } from './verify-native-ui.mjs';

test('native UI reports unavailable when its platform or Xvfb toolchain is missing', () => {
  const script = fileURLToPath(new URL('./verify-native-ui.mjs', import.meta.url));
  const result = spawnSync(process.execPath, [script], {
    encoding: 'utf8',
    env: { PATH: '' },
    timeout: 5_000,
  });
  assert.equal(result.status, 77);
  if (process.platform === 'linux') {
    assert.match(result.stderr, /unavailable:.*Xvfb.*xvfb-run.*xdotool/);
  } else {
    assert.match(result.stderr, /unavailable: native UI gate requires Linux\/X11/);
  }
});

test('native UI tool discovery refuses an incomplete Xvfb toolchain', async () => {
  const temporary = await mkdtemp(path.join(os.tmpdir(), 'mneme-ui-tool-test-'));
  try {
    assert.deepEqual(missingUiTools(temporary), ['Xvfb', 'xvfb-run', 'xdotool']);
    const expectedMissing = [['xvfb-run', 'xdotool'], ['xdotool'], []];
    for (const [index, tool] of ['Xvfb', 'xvfb-run', 'xdotool'].entries()) {
      const executable = path.join(temporary, tool);
      await writeFile(executable, '#!/bin/sh\nexit 0\n');
      await chmod(executable, 0o755);
      assert.deepEqual(missingUiTools(temporary), expectedMissing[index]);
    }
    await writeFile(path.join(temporary, 'xdotool'), '#!/bin/sh\nexit 0\n');
    await chmod(path.join(temporary, 'xdotool'), 0o644);
    assert.deepEqual(missingUiTools(temporary), ['xdotool'], 'a non-executable file is not a tool');
  } finally {
    await rm(temporary, { recursive: true, force: true });
  }
});

test('installed-package gate rejects a package missing either executable', async () => {
  const temporary = await mkdtemp(path.join(os.tmpdir(), 'mneme-installed-test-'));
  const packagePath = path.join(temporary, 'package');
  const bin = path.join(packagePath, 'bin');
  try {
    await mkdir(bin, { recursive: true });
    assert.deepEqual(await missingPackageBinaries(packagePath), ['mneme', 'mneme-desktop']);
    await writeFile(path.join(bin, 'mneme'), '#!/bin/sh\nexit 0\n');
    await chmod(path.join(bin, 'mneme'), 0o755);
    await assert.rejects(assertPackageBinaries(packagePath), /mneme-desktop/);
    await writeFile(path.join(bin, 'mneme-desktop'), '#!/bin/sh\nexit 0\n');
    await chmod(path.join(bin, 'mneme-desktop'), 0o755);
    assert.deepEqual(await missingPackageBinaries(packagePath), []);
    await assertPackageBinaries(packagePath);
  } finally {
    await rm(temporary, { recursive: true, force: true });
  }
});

test('installed-package gate reports a host without Nix as unavailable', () => {
  const script = fileURLToPath(new URL('./verify-installed-package.mjs', import.meta.url));
  const result = spawnSync(process.execPath, [script], {
    encoding: 'utf8',
    env: { PATH: '' },
    timeout: 5_000,
  });
  assert.equal(result.status, 77);
  assert.match(result.stderr, /^unavailable: nix is not on PATH/);
});

test('a timed-out command that ignores SIGTERM receives SIGKILL without procfs', async (t) => {
  const readFile = fs.readFile;
  const stat = t.mock.method(fs, 'readFile', async (file, ...args) => {
    if (typeof file === 'string' && /^\/proc\/\d+\/stat$/.test(file)) {
      throw Object.assign(new Error('no procfs'), { code: 'ENOENT' });
    }
    return readFile(file, ...args);
  });
  t.after(() => {
    stat.mock.restore();
    syncBuiltinESMExports();
  });
  syncBuiltinESMExports();

  // Arm the deadline only after the child installs its handler. Its own timer
  // bounds the test even if escalation regresses and the child is left alive.
  await assert.rejects(runCommand(process.execPath, ['-e', `
    process.on('SIGTERM', () => console.log('received SIGTERM'));
    setTimeout(() => process.exit(0), 4_000);
    process.stdout.write('ready ' + process.pid + '\\n');
  `], { timeoutMs: 100, startTimeoutOnStdoutLine: true }), (error) => {
    assert.match(error.message, /timed out/);
    const output = /^ready (\d+)\nreceived SIGTERM\n$/.exec(error.result.stdout);
    assert.ok(output, `expected readiness and SIGTERM receipt, got ${error.result.stdout}`);
    assert.ok(stat.mock.calls.some(({ arguments: [file] }) => file === `/proc/${output[1]}/stat`),
      'the command was observed with no procfs stat file');
    assert.equal(error.result.signal, 'SIGKILL');
    return true;
  });
});

test('a command past its own deadline is stopped with everything it started', { skip: process.platform !== 'linux' }, async () => {
  const started = Date.now();
  const error = await runCommand(
    'sh',
    ['-c', 'sleep 30 & pid=$!; printf "%s\\n" "$pid"; wait'],
    { timeoutMs: 500, startTimeoutOnStdoutLine: true },
  ).then(() => null, (failure) => failure);
  assert.ok(error, 'the command must fail');
  assert.match(error.message, /timed out/);
  // The orphaned background sleep held the output pipe; closing it this soon
  // means it was stopped too.
  assert.ok(Date.now() - started < 10_000, 'the background child outlived the deadline');
  const backgroundPid = Number(error.result.stdout.trim());
  assert.ok(Number.isInteger(backgroundPid) && backgroundPid > 0);
  const pollDeadline = Date.now() + 500;
  let terminated = await isProcessTerminated(backgroundPid);
  while (!terminated && Date.now() < pollDeadline) {
    await new Promise((resolve) => setTimeout(resolve, 10));
    terminated = await isProcessTerminated(backgroundPid);
  }
  assert.ok(
    terminated,
    `expected background pid ${backgroundPid} to be gone (ESRCH) or zombie (Z)`,
  );
});
