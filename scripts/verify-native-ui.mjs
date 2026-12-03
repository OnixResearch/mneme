#!/usr/bin/env node
// Candidate-only native UI gate: runs the production desktop under Xvfb and
// drives it with real X keyboard input from first launch through a note save.
import { spawn } from 'node:child_process';
import { access, mkdtemp, mkdir, readdir, readFile, rm, stat, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { constants as fsConstants } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { executableInPath, runCommand, unavailableExitCode } from './gate-process.mjs';

const project = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const desktopLogLimit = 3 * 1024 * 1024;
const requiredUiTools = ['Xvfb', 'xvfb-run', 'xdotool'];
const folderQuery = 'open EXISTING folder';
const folderLedger = path.join('.mneme', 'ledger.sqlite3');
const seedNotes = [
  { file: 'Seed note.md', title: 'Seed note', body: 'Synthetic notes for the native UI gate.' },
  { file: 'Field notes.md', title: 'Observations', body: 'A second source, with a title distinct from its filename.' },
  { file: 'Reference/Trail map.md', title: 'Trail map', body: 'A third source, in a nested working directory.' },
].map(({ file, title, body }) => ({ file, title, bytes: Buffer.from(`# ${title}\n\n${body}\n`) }));
const noteTitle = 'Mneme Xvfb Draft Probe';
const noteFile = 'mneme-xvfb-draft-probe.md';
const draftText = 'Typed through Xvfb, focused in the production editor, and kept as a draft.';
const savedText = 'Saved by Ctrl+S.';
const saveAttempts = 3;
// Time for the desktop to finish the previous save command, which it reports
// after the note file is already written; a refused Ctrl+S is retried anyway.
const commandSettleMs = 2_000;
// Autosave counts idle time in ticks: the desktop's 500 ms autosave tick
// (AUTOSAVE_TICK_MILLIS) adds to a count every edit resets, and saves once the
// count reaches mneme-notes editing::autosave::IDLE_MILLIS (2,000 ms). The
// fourth tick can come just over 1,500 ms after the last edit, so a save seen
// sooner than that after typing began can only have come from Ctrl+S.
const autosaveIdleMs = 2_000;
const autosaveTickMs = 500;
const ctrlSAttributionMs = autosaveIdleMs - autosaveTickMs;
const typingAttempts = 8;
const probeText = 'editor-probe';
const noteCreationAttempts = 5;

export function missingUiTools(searchPath = process.env.PATH ?? '') {
  return requiredUiTools.filter((program) => !executableInPath(program, searchPath));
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

/** Every persisted editor draft below `directory`, bounded. */
async function draftsIn(directory, depth = 0, budget = { entries: 0 }, found = []) {
  if (depth > 12 || budget.entries > 4_000) return found;
  let entries;
  try {
    entries = await readdir(directory, { withFileTypes: true });
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return found;
    throw error;
  }
  for (const entry of entries) {
    budget.entries += 1;
    if (budget.entries > 4_000) return found;
    const candidate = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      await draftsIn(candidate, depth + 1, budget, found);
    } else if (entry.isFile() && entry.name.endsWith('.json')) {
      try {
        const value = JSON.parse(await readFile(candidate, 'utf8'));
        if (typeof value.source === 'string' && typeof value.path === 'string') {
          found.push({ file: candidate, notePath: value.path, source: value.source });
        }
      } catch {
        // Other bounded JSON artifacts in the temporary vault are not drafts.
      }
    }
  }
  return found;
}

/** The draft of the gate's own note that holds `sourceText`, if one exists. */
async function findDraft(vault, sourceText) {
  const drafts = await draftsIn(vault);
  return drafts.find((draft) => path.basename(draft.notePath) === noteFile
    && draft.source.includes(sourceText))?.file ?? null;
}

async function describeDrafts(vault) {
  const drafts = await draftsIn(vault);
  if (drafts.length === 0) return 'no drafts were persisted';
  return drafts
    .map((draft) => `${draft.notePath}: ${JSON.stringify(draft.source.slice(0, 80))}`)
    .join('\n');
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

async function noteContains(notePath, text) {
  return (await readFile(notePath, 'utf8').catch(() => '')).includes(text);
}

/**
 * Wait until autosave has committed `text` to the note and the UI has
 * discarded its draft, so no save lands in the middle of the next input.
 */
async function awaitAutosave(vault, notePath, text, label) {
  await waitFor(
    async () => (await noteContains(notePath, text)) && !(await findDraft(vault, text)),
    label,
    15_000,
  );
}

function xdotool(args, timeoutMs = 5_000) {
  return runCommand('xdotool', args, { cwd: project, timeoutMs });
}

function startDesktop(desktopBinary) {
  const child = spawn(desktopBinary, [], {
    cwd: process.env.HOME,
    env: process.env,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  const log = [];
  let logBytes = 0;
  for (const stream of [child.stdout, child.stderr]) {
    stream.on('data', (chunk) => {
      const bounded = chunk.subarray(0, Math.max(0, desktopLogLimit - logBytes));
      log.push(bounded.toString('utf8'));
      logBytes += bounded.length;
    });
  }
  let hasExited = false;
  child.once('close', () => { hasExited = true; });
  const stop = async () => {
    if (hasExited) return;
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
  };
  return { log, stop };
}

async function focusMainWindow() {
  const search = await xdotool(['search', '--sync', '--onlyvisible', '--name', '^Mneme$'], 45_000);
  const window = search.stdout.trim().split(/\s+/)[0];
  if (!window || !/^\d+$/.test(window)) throw new Error('Mneme window identity is missing');
  await xdotool(['windowfocus', '--sync', window]);
}

async function openExistingFolder(vault) {
  if ((await readdir(vault)).includes('.mneme')) {
    throw new Error('the synthetic folder already has a workspace before keyboard input');
  }
  await xdotool(['key', '--clearmodifiers', 'ctrl+k']);
  await delay(250); // Let Iced mount and focus the palette's text input.
  await xdotool(['type', '--clearmodifiers', '--delay', '20', folderQuery]);
  await xdotool(['key', 'Return']);
  // Let Iced apply the picker transition; no click or Tab may supply focus.
  await delay(250);
  await xdotool(['type', '--clearmodifiers', '--delay', '20', vault]);
  await xdotool(['key', 'Return']);
  await waitFor(async () => {
    try {
      return (await stat(path.join(vault, folderLedger))).isFile();
    } catch (error) {
      if (error.code === 'ENOENT') return false;
      throw error;
    }
  }, `Ctrl+K → ${folderQuery} → absolute path to create ${folderLedger}`, 30_000);
}

async function verifyFolderImports(vault, cliBinary) {
  const workspace = path.dirname(path.join(vault, folderLedger));
  const layout = await readFile(path.join(workspace, 'working-tree'), 'utf8');
  if (layout.trim() !== '..') throw new Error('the opened workspace does not use the folder as its working tree');
  // This is a read-only query of the desktop-created ledger, not a CLI import.
  const { stdout } = await runCommand(cliBinary, ['document', 'list', workspace, '--scope', 'user:default'], {
    cwd: process.env.HOME,
    timeoutMs: 15_000,
  });
  const { documents } = JSON.parse(stdout);
  const importedNotes = [];
  for (const { file, title, bytes } of seedNotes) {
    if (!(await readFile(path.join(vault, file))).equals(bytes)) {
      throw new Error(`opening and editing the folder changed the original bytes of ${file}`);
    }
    const document = documents.find((item) => item.path === file);
    if (document?.title !== title || !document.recordId || !document.sourceRevisionId) {
      throw new Error(`no committed import for ${file} with title ${JSON.stringify(title)}; documents: ${JSON.stringify(documents)}`);
    }
    const { recordId, sourceRevisionId } = document;
    importedNotes.push({ path: file, title, recordId, sourceRevisionId });
  }
  return importedNotes;
}

/**
 * Create the gate's note. A desktop still loading its folder ignores Ctrl+N,
 * so retry until the note file appears, closing any half-open title prompt
 * with Escape first.
 */
async function createNote(vault) {
  for (let attempt = 1; attempt <= noteCreationAttempts; attempt += 1) {
    if (attempt > 1) await xdotool(['key', 'Escape']);
    await xdotool(['key', '--clearmodifiers', 'ctrl+n']);
    await delay(250);
    await xdotool(['type', '--clearmodifiers', '--delay', '20', noteTitle]);
    await xdotool(['key', 'Return']);
    const notePath = await waitFor(() => findCreatedNote(vault, noteFile), 'the new Markdown note file', 10_000)
      .catch(() => null);
    if (notePath) return notePath;
  }
  throw new Error(`no note file appeared after ${noteCreationAttempts} attempts`);
}

/**
 * Replace the editor's text with `text` until a draft of the gate's note holds
 * all of it, then wait for autosave to commit it. Keys sent while focus is
 * still moving (the note opening, the source toggle building its editor) are
 * dropped, so a partial result is retried; every key repeated is idempotent.
 */
async function typeUntilDrafted(vault, notePath, text) {
  for (let attempt = 1; attempt <= typingAttempts; attempt += 1) {
    await xdotool(['key', '--clearmodifiers', 'ctrl+1']);
    await xdotool(['key', '--clearmodifiers', 'ctrl+a']);
    await xdotool(['type', '--clearmodifiers', '--delay', '8', text]);
    const draft = await waitFor(() => findDraft(vault, text), 'a draft holding the typed text', 5_000)
      .catch(() => null);
    if (draft) {
      await awaitAutosave(vault, notePath, text, 'autosave of the typed text');
      return { draft, attempts: attempt };
    }
  }
  throw new Error(`the editor never kept ${JSON.stringify(text)} after ${typingAttempts} attempts; drafts:\n${await describeDrafts(vault)}`);
}

/**
 * Type fresh text and press Ctrl+S at once; return how soon after typing began
 * the note held it. Every edit follows `typingStarted`, so only Ctrl+S can save
 * within `ctrlSAttributionMs`. The desktop refuses a save while its previous
 * command (an autosave) is still finishing, so an attempt that does not save
 * in time is left to autosave and retried with new text; no number of retries
 * lets autosave alone pass.
 */
async function saveWithCtrlS(vault, notePath) {
  for (let attempt = 1; attempt <= saveAttempts; attempt += 1) {
    await delay(commandSettleMs);
    const text = `${savedText} Attempt ${attempt}.`;
    await xdotool(['key', '--clearmodifiers', 'ctrl+a']);
    const typingStarted = Date.now();
    await xdotool(['type', '--clearmodifiers', '--delay', '4', text]);
    if (await noteContains(notePath, text)) {
      throw new Error('the note held the new text before Ctrl+S was pressed');
    }
    await xdotool(['key', '--clearmodifiers', 'ctrl+s']);
    while (Date.now() - typingStarted < ctrlSAttributionMs) {
      if (await noteContains(notePath, text)) {
        return { elapsedMs: Date.now() - typingStarted, attempts: attempt };
      }
      await delay(20);
    }
    await awaitAutosave(vault, notePath, text, 'autosave of the text Ctrl+S did not save');
  }
  throw new Error(
    `no save landed within ${ctrlSAttributionMs} ms of typing in ${saveAttempts} attempts; autosave can save that soon after an edit, so Ctrl+S was not shown to save`,
  );
}

async function driveDesktop(vault, desktopBinary, cliBinary) {
  if (!process.env.DISPLAY || process.env.WAYLAND_DISPLAY || process.env.WAYLAND_SOCKET) {
    throw new Error('native UI driver requires DISPLAY with Wayland disabled');
  }
  const desktop = startDesktop(desktopBinary);
  try {
    await focusMainWindow();
    await openExistingFolder(vault);
    const notePath = await createNote(vault);
    // The note opens rendered; prove the editor takes input before toggling.
    const probe = await typeUntilDrafted(vault, notePath, probeText);
    await xdotool(['key', '--clearmodifiers', 'ctrl+e']);
    const draft = await typeUntilDrafted(vault, notePath, draftText);
    const save = await saveWithCtrlS(vault, notePath);
    await desktop.stop();
    const importedNotes = await verifyFolderImports(vault, cliBinary);
    console.log(JSON.stringify({
      gate: 'native-ui',
      disposition: 'passed',
      desktopBinary,
      cliBinary,
      desktopArgs: [],
      input: `xdotool Ctrl+K/${folderQuery}/Return/absolute folder path/Return, Ctrl+N/title/Return, Ctrl+1/Ctrl+A/probe, Ctrl+E, Ctrl+1/Ctrl+A/text, Ctrl+A/text/Ctrl+S`,
      folderLedger,
      importedNotes,
      originalsByteIdentical: true,
      probeAttempts: probe.attempts,
      draftAttempts: draft.attempts,
      draftArtifact: path.relative(vault, draft.draft),
      autosaved: true,
      note: path.relative(vault, notePath),
      ctrlSSavedWithinMs: save.elapsedMs,
      saveAttempts: save.attempts,
      ctrlSAttributionMs,
    }));
  } catch (error) {
    throw new Error(`${error.message}\nDesktop output:\n${desktop.log.join('')}`);
  } finally {
    await desktop.stop();
  }
}

async function buildBinaries() {
  // No own deadline: the verification runner times the gate and kills its group.
  const build = await runCommand('cargo', ['build', '--locked', '-p', 'mneme-desktop', '-p', 'mneme-cli'], { cwd: project });
  process.stdout.write(build.stdout);
  process.stderr.write(build.stderr);
  return path.resolve(project, process.env.CARGO_TARGET_DIR || 'target', 'debug', 'mneme-desktop');
}

function isolatedEnvironment(temporary) {
  const environment = { ...process.env };
  delete environment.WAYLAND_DISPLAY;
  delete environment.WAYLAND_SOCKET;
  delete environment.MNEME_WORKSPACE;
  return Object.assign(environment, {
    HOME: path.join(temporary, 'home'),
    TMPDIR: path.join(temporary, 'tmp'),
    XDG_CACHE_HOME: path.join(temporary, 'cache'),
    XDG_CONFIG_HOME: path.join(temporary, 'config'),
    XDG_DATA_HOME: path.join(temporary, 'data'),
    XDG_RUNTIME_DIR: path.join(temporary, 'runtime'),
    XDG_STATE_HOME: path.join(temporary, 'state'),
  });
}

async function runUnderXvfb(vault, desktopBinary, cliBinary, environment) {
  const args = ['-a', '-s', '-screen 0 1440x1000x24', process.execPath, fileURLToPath(import.meta.url), '--drive', vault, desktopBinary, cliBinary];
  try {
    const ui = await runCommand('xvfb-run', args, { cwd: project, env: environment, timeoutMs: 360_000 });
    process.stdout.write(ui.stdout);
    process.stderr.write(ui.stderr);
  } catch (error) {
    if (/Xvfb failed to start/.test(error.result?.stderr ?? '')) {
      console.error('unavailable: Xvfb failed to start on this host');
      process.exitCode = unavailableExitCode;
      return;
    }
    throw error;
  }
}

async function main() {
  if (process.platform !== 'linux') {
    console.error('unavailable: native UI gate requires Linux/X11');
    process.exitCode = unavailableExitCode;
    return;
  }
  const missing = missingUiTools();
  if (missing.length > 0) {
    console.error(`unavailable: Nix UI tools are missing from PATH: ${missing.join(', ')}`);
    process.exitCode = unavailableExitCode;
    return;
  }
  const args = process.argv.slice(2);
  if (args[0] === '--drive') {
    await driveDesktop(args[1], args[2], args[3]);
    return;
  }
  if (args.length > 0 && !(args.length === 2 && args[0] === '--desktop-bin' && args[1])) {
    throw new Error('usage: node scripts/verify-native-ui.mjs [--desktop-bin PATH_TO_PACKAGED_MNEME_DESKTOP]');
  }
  const temporary = await mkdtemp(path.join(path.resolve(os.tmpdir()), 'mneme-native-ui-'));
  try {
    const environment = isolatedEnvironment(temporary);
    const vault = path.join(temporary, 'Existing Markdown Notes');
    for (const directory of [environment.HOME, environment.TMPDIR, environment.XDG_CACHE_HOME,
      environment.XDG_CONFIG_HOME, environment.XDG_DATA_HOME, environment.XDG_RUNTIME_DIR, environment.XDG_STATE_HOME]) {
      await mkdir(directory, { mode: 0o700 });
    }
    for (const { file, bytes } of seedNotes) {
      const original = path.join(vault, file);
      await mkdir(path.dirname(original), { recursive: true });
      await writeFile(original, bytes);
    }
    const desktopBinary = args.length === 0 ? await buildBinaries() : path.resolve(args[1]);
    const cliBinary = path.join(path.dirname(desktopBinary), 'mneme');
    await access(desktopBinary, fsConstants.X_OK);
    await access(cliBinary, fsConstants.X_OK);
    await runUnderXvfb(vault, desktopBinary, cliBinary, environment);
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
