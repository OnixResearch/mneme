#!/usr/bin/env node
import { access, mkdir, mkdtemp, rm, stat } from 'node:fs/promises';
import { constants as fsConstants } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { executableInPath, runCommand, unavailableExitCode } from './gate-process.mjs';

const project = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const requiredBinaries = ['mneme', 'mneme-desktop'];

export async function missingPackageBinaries(packagePath) {
  const missing = [];
  for (const name of requiredBinaries) {
    const executable = path.join(packagePath, 'bin', name);
    try {
      const metadata = await stat(executable);
      await access(executable, fsConstants.X_OK);
      if (!metadata.isFile()) missing.push(name);
    } catch {
      missing.push(name);
    }
  }
  return missing;
}

export async function assertPackageBinaries(packagePath) {
  const missing = await missingPackageBinaries(packagePath);
  if (missing.length > 0) {
    throw new Error(`installed package is missing executable binaries: ${missing.join(', ')}`);
  }
}

function show(result) {
  process.stdout.write(result.stdout);
  process.stderr.write(result.stderr);
}

async function runScrubbed(executable, args, environment, workspace) {
  return runCommand('env', [
    '-i',
    `PATH=${environment.PATH}`,
    `HOME=${environment.HOME}`,
    `TMPDIR=${environment.TMPDIR}`,
    executable,
    ...args,
  ], { cwd: workspace, env: process.env, timeoutMs: 60_000 });
}

// A Nix that cannot reach its store daemon is missing infrastructure, not a
// failed package.
const unreachableStore = /cannot connect to socket|cannot connect to daemon|Connection refused/;

/** Build the package; null when this host's Nix is unavailable. */
async function buildPackage() {
  try {
    // No own deadline: the verification runner times the gate and kills its group.
    return await runCommand('nix', [
      'build', '.#default', '--no-link', '--print-out-paths', '--no-write-lock-file',
    ], { cwd: project });
  } catch (error) {
    if (unreachableStore.test(error.result?.stderr ?? '')) return null;
    throw error;
  }
}

async function main() {
  if (!executableInPath('nix')) {
    console.error('unavailable: nix is not on PATH');
    process.exitCode = unavailableExitCode;
    return;
  }
  const temporary = await mkdtemp(path.join(os.tmpdir(), 'mneme-installed-package-'));
  try {
    const home = path.join(temporary, 'home');
    const scratch = path.join(temporary, 'scratch');
    const emptyPath = path.join(temporary, 'empty-bin');
    const workspace = path.join(temporary, 'workspace');
    for (const directory of [home, scratch, emptyPath]) await mkdir(directory, { recursive: true });

    const build = await buildPackage();
    if (build === null) {
      console.error('unavailable: Nix cannot reach its store daemon');
      process.exitCode = unavailableExitCode;
      return;
    }
    show(build);
    const storePaths = build.stdout
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter((line) => /^\/nix\/store\/[a-z0-9]{32}-/.test(line));
    if (storePaths.length !== 1) {
      throw new Error(`expected one Nix store path, found ${storePaths.length}`);
    }
    const storePath = storePaths[0];
    console.log(JSON.stringify({ gate: 'installed-package', storePath }));
    await assertPackageBinaries(storePath);
    const environment = { PATH: emptyPath, HOME: home, TMPDIR: scratch };
    const cli = path.join(storePath, 'bin', 'mneme');
    const desktop = path.join(storePath, 'bin', 'mneme-desktop');
    const initialized = await runScrubbed(cli, ['workspace', 'init', workspace], environment, temporary);
    show(initialized);
    const status = await runScrubbed(cli, ['workspace', 'status', workspace], environment, temporary);
    show(status);
    const help = await runScrubbed(desktop, ['--help'], environment, temporary);
    show(help);
    if (!help.stdout.includes('Usage: mneme-desktop')) {
      throw new Error('installed mneme-desktop --help did not print its usage');
    }
    console.log(JSON.stringify({
      gate: 'installed-package',
      disposition: 'passed',
      storePath,
      scrubbedPath: environment.PATH,
      workspaceStatus: status.code,
      desktopHelp: 'passed',
    }));
  } finally {
    await rm(temporary, { recursive: true, force: true });
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    console.error(`installed-package gate failed: ${error.message}`);
    process.exitCode = 1;
  });
}
