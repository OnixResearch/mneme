#!/usr/bin/env node
// Fetch and build the two pinned native backends for the Mermaid experiment.
// This script runs git and cargo only. It never executes an upstream repository
// script, test harness, package manager lifecycle hook, or browser.

import { spawnSync } from 'node:child_process';
import { copyFile, mkdir, readFile, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const mermanRevision = '8fbe226a7072ea4da9895e5d760f93a38cb59ff0';
const peleRevision = '37e044be98ea91431ac4f3f4de78bd1f55e9f4c8';

function usage(message) {
  if (message) console.error(`error: ${message}`);
  console.error(
    'usage: node experiments/mermaid/prepare-backends.mjs ' +
      '[--root DIR] [--merman-rev SHA] [--pele-rev SHA]',
  );
  process.exit(2);
}

function argumentsOrUsage(argv) {
  const options = {
    root: '/tmp/mneme-mermaid-eval',
    mermanRevision,
    peleRevision,
  };
  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    const equals = argument.indexOf('=');
    const key = equals === -1 ? argument : argument.slice(0, equals);
    const inline = equals === -1 ? undefined : argument.slice(equals + 1);
    const value = () => {
      if (inline !== undefined) return inline;
      index += 1;
      if (index >= argv.length) usage(`missing value for ${key}`);
      return argv[index];
    };
    switch (key) {
      case '--root': options.root = path.resolve(value()); break;
      case '--merman-rev': options.mermanRevision = value(); break;
      case '--pele-rev': options.peleRevision = value(); break;
      case '--help': usage(); break;
      default: usage(`unknown argument ${argument}`);
    }
  }
  for (const revision of [options.mermanRevision, options.peleRevision]) {
    if (!/^[0-9a-f]{40}$/.test(revision)) usage('revisions must be full 40-character lowercase commits');
  }
  return options;
}

function run(command, args, options = {}) {
  const result = spawnSync(command, args, {
    cwd: options.cwd,
    env: { ...process.env, ...options.env },
    stdio: options.capture ? 'pipe' : 'inherit',
    encoding: 'utf8',
    timeout: options.timeoutMs ?? 1_800_000,
  });
  if (result.error) throw new Error(`${command}: ${result.error.message}`);
  if (result.status !== 0) {
    const detail = options.capture ? firstLine(result.stderr) : null;
    throw new Error(`${command} ${args.join(' ')} exited ${result.status}${detail ? `: ${detail}` : ''}`);
  }
  return result.stdout ?? '';
}

function firstLine(text) {
  return String(text ?? '').split(/\r?\n/).find((line) => line.trim().length > 0) ?? null;
}

async function directoryExists(directory) {
  try {
    return (await stat(directory)).isDirectory();
  } catch {
    return false;
  }
}

async function checkout(name, url, revision, root) {
  const directory = path.join(root, name);
  if (!(await directoryExists(path.join(directory, '.git')))) {
    await mkdir(directory, { recursive: true });
    run('git', ['init'], { cwd: directory });
    run('git', ['remote', 'add', 'origin', url], { cwd: directory });
  }
  const remote = run('git', ['remote', 'get-url', 'origin'], { cwd: directory, capture: true }).trim();
  if (remote !== url) throw new Error(`${directory} has remote ${remote}, expected ${url}`);
  const dirty = run('git', ['status', '--porcelain'], { cwd: directory, capture: true }).trim();
  if (dirty) throw new Error(`${directory} has local changes; refusing to replace them`);
  const current = run('git', ['rev-parse', 'HEAD'], { cwd: directory, capture: true }).trim();
  if (current !== revision) {
    run('git', ['fetch', '--depth', '1', 'origin', revision], { cwd: directory });
    run('git', ['checkout', '--detach', 'FETCH_HEAD'], { cwd: directory });
  }
  const checkedOut = run('git', ['rev-parse', 'HEAD'], { cwd: directory, capture: true }).trim();
  if (checkedOut !== revision) throw new Error(`${directory} is at ${checkedOut}, expected ${revision}`);
  return directory;
}

async function main() {
  const options = argumentsOrUsage(process.argv.slice(2));
  const root = options.root;
  const target = path.join(root, 'target');
  const bin = path.join(root, 'bin');
  await mkdir(root, { recursive: true });
  await mkdir(bin, { recursive: true });
  const merman = await checkout(
    'merman',
    'https://github.com/Latias94/merman',
    options.mermanRevision,
    root,
  );
  const pele = await checkout(
    'pele-rs',
    'https://github.com/vijayksingh/pele-rs',
    options.peleRevision,
    root,
  );
  run(
    'cargo',
    [
      'build',
      '--release',
      '--locked',
      '-p',
      'merman-cli',
      '--no-default-features',
      '--features',
      'svg,diagram-flowchart,diagram-sequence',
    ],
    { cwd: merman, env: { CARGO_TARGET_DIR: target } },
  );
  const mermanBinary = path.join(target, 'release/merman-cli');
  await copyFile(mermanBinary, path.join(bin, 'merman-cli'));

  const harness = path.join(root, 'pele-harness');
  await mkdir(path.join(harness, 'src'), { recursive: true });
  const pelePath = path.join(pele, 'crates/pele').replaceAll('\\', '/');
  await writeFile(
    path.join(harness, 'Cargo.toml'),
    [
      '[package]',
      'name = "pele-harness"',
      'version = "0.1.0"',
      'edition = "2021"',
      '',
      '[dependencies]',
      `pele = { package = "pele-rs", path = ${JSON.stringify(pelePath)} }`,
      '',
    ].join('\n'),
  );
  await writeFile(path.join(harness, 'src/main.rs'), await readFile(path.join(here, 'harness/pele-main.rs')));
  run('cargo', ['build', '--release'], {
    cwd: harness,
    env: { CARGO_TARGET_DIR: target },
  });
  await copyFile(path.join(target, 'release/pele-harness'), path.join(bin, 'pele-harness'));

  console.log(`merman: ${path.join(bin, 'merman-cli')}`);
  console.log(`pele:   ${path.join(bin, 'pele-harness')}`);
  console.log('');
  console.log('Next:');
  console.log(
    `node experiments/mermaid/run.mjs --merman-bin ${path.join(bin, 'merman-cli')} ` +
      `--pele-bin ${path.join(bin, 'pele-harness')} --merman-src ${merman} ` +
      `--pele-src ${pele} --out ${path.join(root, 'mermaid-report.json')} --cutoff-probe`,
  );
}

main().catch((error) => {
  console.error(`error: ${error.message}`);
  process.exit(2);
});
