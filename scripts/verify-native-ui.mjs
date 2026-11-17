#!/usr/bin/env node
import { spawn } from 'node:child_process';
import { access, mkdtemp, mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { constants as fsConstants, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const project = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const outputLimit = 3 * 1024 * 1024;
const requiredUiTools = ['Xvfb', 'xvfb-run', 'xdotool'];
const noteTitle = 'Mneme Xvfb Draft Probe';
const draftText = 'Typed through Xvfb, focused in the production editor, and saved.';

function executableInPath(program, searchPath = process.env.PATH ?? '') {
  return searchPath.split(path.delimiter).some((directory) => {
    if (!directory) return false;
    try {
      const candidate = path.join(directory, program);
      const metadata = statSync(candidate);
      return metadata.isFile() && isExecutable(metadata);
    } catch {
      return false;
    }
  });
}

function isExecutable(metadata) {
  return (metadata.mode & 0o111) !== 0;
}

export function missingUiTools(searchPath = process.env.PATH ?? '') {
  return requiredUiTools.filter((program) => !executableInPath(program, searchPath));
}

function runCommand(program, args, { cwd = project, env = process.env, timeoutMs = 30_000 } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(program, args, { cwd, env, stdio: ['ignore', 'pipe', 'pipe'] });
    const stdout = [];
    const stderr = [];
    let captured = 0;
    let timedOut = false;
    let outputExceeded = false;
    const timer = setTimeout(() => {
      timedOut = true;
      child.kill('SIGTERM');
      setTimeout(() => child.kill('SIGKILL'), 2_000).unref();
    }, timeoutMs);
    const capture = (chunks) => (chunk) => {
      const remaining = outputLimit - captured;
      if (chunk.length > remaining) {
        outputExceeded = true;
        child.kill('SIGTERM');
        return;
      }
      captured += chunk.length;
      chunks.push(chunk);
    };
    child.stdout.on('data', capture(stdout));
    child.stderr.on('data', capture(stderr));
    child.once('error', (error) => {
      clearTimeout(timer);
      reject(error);
    });
    child.once('close', (code, signal) => {
      clearTimeout(timer);
      const result = {
        code,
        signal,
        stdout: Buffer.concat(stdout).toString('utf8'),
        stderr: Buffer.concat(stderr).toString('utf8'),
      };
      if (timedOut || outputExceeded || code !== 0 || signal) {
        reject(new Error(
          `${program} ${args.join(' ')} failed (${timedOut ? 'timed out' : outputExceeded ? 'output limit' : `exit ${code ?? signal}`}):\n${result.stderr}${result.stdout}`,
        ));
      } else {
        resolve(result);
      }
    });
  });
}

function delay(milliseconds) {
  return new Promise((resolve) => setTimeout(resolve, milliseconds));
}

async function waitFor(predicate, label, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const value = await predicate();
    if (value) return value;
    await delay(100);
  }
  throw new Error(`timed out waiting for ${label}`);
}

async function findDraft(directory, sourceText, depth = 0, budget = { entries: 0 }) {
  if (depth > 12 || budget.entries > 4_000) return null;
  let entries;
  try {
    entries = await readdir(directory, { withFileTypes: true });
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
  for (const entry of entries) {
    budget.entries += 1;
    if (budget.entries > 4_000) return null;
    const candidate = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      const found = await findDraft(candidate, sourceText, depth + 1, budget);
      if (found) return found;
    } else if (entry.isFile() && entry.name.endsWith('.json')) {
      try {
        const value = JSON.parse(await readFile(candidate, 'utf8'));
        if (typeof value.source === 'string' && value.source.includes(sourceText)) return candidate;
      } catch {
        // Other bounded JSON artifacts in the temporary vault are not drafts.
      }
    }
  }
  return null;
}

async function findSavedNote(directory, sourceText, depth = 0, budget = { entries: 0 }) {
  if (depth > 12 || budget.entries > 4_000) return null;
  let entries;
  try {
    entries = await readdir(directory, { withFileTypes: true });
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
  for (const entry of entries) {
    budget.entries += 1;
    if (budget.entries > 4_000) return null;
    const candidate = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      if (entry.name.startsWith('.')) continue;
      const found = await findSavedNote(candidate, sourceText, depth + 1, budget);
      if (found) return found;
    } else if (entry.isFile() && /\.(md|adoc)$/i.test(entry.name)) {
      const source = await readFile(candidate, 'utf8').catch(() => '');
      if (source.includes(sourceText)) return candidate;
    }
  }
  return null;
}

async function findCreatedNote(directory, expectedName, depth = 0, budget = { entries: 0 }) {
  if (depth > 12 || budget.entries > 4_000) return null;
  let entries;
  try {
    entries = await readdir(directory, { withFileTypes: true });
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
  for (const entry of entries) {
    budget.entries += 1;
    if (budget.entries > 4_000) return null;
    const candidate = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      if (entry.name.startsWith('.')) continue;
      const found = await findCreatedNote(candidate, expectedName, depth + 1, budget);
      if (found) return found;
    } else if (entry.isFile() && entry.name === expectedName) {
      return candidate;
    }
  }
  return null;
}

function xdotool(args, env = process.env, timeoutMs = 5_000) {
  return runCommand('xdotool', args, { env, timeoutMs });
}

async function driveDesktop(vault, desktopBinary) {
  if (!process.env.DISPLAY || process.env.WAYLAND_DISPLAY) {
    throw new Error('native UI driver requires DISPLAY and an unset WAYLAND_DISPLAY');
  }
  const child = spawn(desktopBinary, ['--folder', vault], {
    cwd: project,
    env: process.env,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  const log = [];
  let logBytes = 0;
  for (const stream of [child.stdout, child.stderr]) {
    stream.on('data', (chunk) => {
      const available = outputLimit - logBytes;
      if (available <= 0) return;
      const bounded = chunk.subarray(0, available);
      log.push(bounded.toString('utf8'));
      logBytes += bounded.length;
    });
  }
  let exited = false;
  child.once('close', () => { exited = true; });
  try {
    const windowResult = await runCommand(
      'xdotool',
      ['search', '--sync', '--onlyvisible', '--name', '^Mneme$'],
      { timeoutMs: 45_000 },
    );
    const window = windowResult.stdout.trim().split(/\s+/)[0];
    if (!window || !/^\d+$/.test(window)) throw new Error('Mneme window identity is missing');
    await xdotool(['windowfocus', '--sync', window]);
    await xdotool(['key', '--clearmodifiers', 'ctrl+n']);
    await delay(250);
    await xdotool(['type', '--clearmodifiers', '--delay', '20', noteTitle]);
    await xdotool(['key', 'Return']);
    const notePath = await waitFor(
      () => findCreatedNote(vault, 'mneme-xvfb-draft-probe.md'),
      'the new Markdown note file',
      20_000,
    );
    // The file is committed before the UI finishes opening it and its panes.
    await delay(15_000);
    await xdotool(['key', '--clearmodifiers', 'ctrl+e']);
    await delay(100);
    await xdotool(['key', '--clearmodifiers', 'ctrl+1']);
    await delay(100);
    await xdotool(['key', 'ctrl+a']);
    await xdotool(['type', '--clearmodifiers', '--delay', '8', draftText]);
    const draftPath = await waitFor(
      () => findDraft(vault, draftText),
      'the persisted unsaved editor draft',
      15_000,
    );
    await xdotool(['key', '--clearmodifiers', 'ctrl+s']);
    const savedPath = await waitFor(
      () => findSavedNote(vault, draftText),
      'the note file after Ctrl+S',
      20_000,
    );
    console.log(JSON.stringify({
      gate: 'native-ui',
      disposition: 'passed',
      input: 'xdotool Ctrl+N/title/Return/Ctrl+E/Ctrl+1/Ctrl+A/text/Ctrl+S',
      draftPersisted: true,
      draftArtifact: path.relative(vault, draftPath),
      initialNote: path.relative(vault, notePath),
      savedNote: path.relative(vault, savedPath),
    }));
  } catch (error) {
    throw new Error(`${error.message}\nDesktop output:\n${log.join('')}`);
  } finally {
    if (!exited) {
      child.kill('SIGTERM');
      const didClose = await new Promise((resolve) => {
        const timer = setTimeout(() => resolve(false), 2_000);
        child.once('close', () => {
          clearTimeout(timer);
          resolve(true);
        });
      });
      if (!didClose) {
        child.kill('SIGKILL');
        await new Promise((resolve) => child.once('close', resolve));
      }
    }
  }
}

async function main() {
  if (process.platform !== 'linux') {
    console.error('unavailable: native UI gate requires Linux/X11');
    process.exitCode = 77;
    return;
  }
  const missing = missingUiTools();
  if (missing.length > 0) {
    console.error(`unavailable: Nix UI tools are missing from PATH: ${missing.join(', ')}`);
    process.exitCode = 77;
    return;
  }
  if (process.argv[2] === '--drive') {
    await driveDesktop(process.argv[3], process.argv[4]);
    return;
  }
  const temporary = await mkdtemp(path.join(os.tmpdir(), 'mneme-native-ui-'));
  const vault = path.join(temporary, 'vault');
  const home = path.join(temporary, 'home');
  const temporaryDirectory = path.join(temporary, 'tmp');
  const data = path.join(temporary, 'data');
  const config = path.join(temporary, 'config');
  const state = path.join(temporary, 'state');
  try {
    for (const directory of [vault, home, temporaryDirectory, data, config, state]) {
      await mkdir(directory, { recursive: true });
    }
    await writeFile(path.join(vault, 'Seed note.md'), '# Seed note\n\nSynthetic folder vault for native UI verification.\n');
    const build = await runCommand('cargo', ['build', '--locked', '-p', 'mneme-desktop'], {
      cwd: project,
      timeoutMs: 20 * 60 * 1_000,
    });
    process.stdout.write(build.stdout);
    process.stderr.write(build.stderr);
    const target = process.env.CARGO_TARGET_DIR || path.join(project, 'target');
    const desktopBinary = path.join(target, 'debug', 'mneme-desktop');
    await access(desktopBinary, fsConstants.X_OK);
    const uiEnvironment = { ...process.env };
    delete uiEnvironment.WAYLAND_DISPLAY;
    delete uiEnvironment.MNEME_WORKSPACE;
    Object.assign(uiEnvironment, {
      HOME: home,
      TMPDIR: temporaryDirectory,
      XDG_CONFIG_HOME: config,
      XDG_DATA_HOME: data,
      XDG_STATE_HOME: state,
    });
    const ui = await runCommand(
      'xvfb-run',
      [
        '-a',
        '-s',
        '-screen 0 1440x1000x24',
        process.execPath,
        fileURLToPath(import.meta.url),
        '--drive',
        vault,
        desktopBinary,
      ],
      { cwd: project, env: uiEnvironment, timeoutMs: 180_000 },
    );
    process.stdout.write(ui.stdout);
    process.stderr.write(ui.stderr);
  } finally {
    await rm(temporary, { recursive: true, force: true });
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    console.error(`native UI gate failed: ${error.message}`);
    process.exitCode = 1;
  });
}
