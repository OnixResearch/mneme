import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmod, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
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
    for (const tool of ['Xvfb', 'xvfb-run', 'xdotool']) {
      const executable = path.join(temporary, tool);
      await writeFile(executable, '#!/bin/sh\nexit 0\n');
      await chmod(executable, 0o755);
    }
    assert.deepEqual(missingUiTools(temporary), []);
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
