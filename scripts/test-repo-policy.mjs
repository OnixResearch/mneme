import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  CEILINGS_PATH,
  LOC_CEILINGS_PATH,
  MAX_PRODUCTION_RS_LOC,
  locCeilingDocument,
  maskRust,
  suppressionsIn,
} from './check-repo-policy.mjs';

const script = fileURLToPath(new URL('./check-repo-policy.mjs', import.meta.url));
const repository = path.resolve(path.dirname(script), '..');
const ceilingFile = (ceilings) => `${JSON.stringify({ format: 'mneme.suppression-ceilings', version: 1, ceilings }, null, 2)}\n`;

async function fixture(t, files, ceilings = {}) {
  const root = await mkdtemp(path.join(os.tmpdir(), 'mneme-repo-policy-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const write = async (file, text) => {
    await mkdir(path.dirname(path.join(root, file)), { recursive: true });
    await writeFile(path.join(root, file), text);
  };
  await write('package.json', JSON.stringify({ private: true, devDependencies: { tool: '1.0.0' } }));
  await write(CEILINGS_PATH, ceilingFile(ceilings));
  for (const [file, text] of Object.entries(files)) await write(file, text);
  const run = (...args) => {
    const result = spawnSync(process.execPath, [script, '--root', root, ...args], { encoding: 'utf8' });
    if (result.error) throw result.error;
    return { status: result.status, output: `${result.stdout}${result.stderr}` };
  };
  return { root, write, run };
}

const passes = (result) => assert.equal(result.status, 0, result.output);
const fails = (result, message) => {
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, message);
};

test('the repository satisfies its own policy and the check is not vacuous', () => {
  const result = spawnSync(process.execPath, [script], { cwd: repository, encoding: 'utf8' });
  assert.equal(result.status, 0, `${result.stdout}${result.stderr}`);
  const [, rustFiles, suppressions, banned] = /(\d+) Rust files, (\d+) bug-class suppressions within ceilings \((\d+) of/
    .exec(result.stdout) ?? [];
  assert.ok(Number(rustFiles) > 100, result.stdout);
  assert.equal(Number(suppressions), 0, result.stdout);
  assert.ok(Number(banned) >= 16, result.stdout);
});

test('a bug-class suppression without a ceiling fails; other lints are not policed', async (t) => {
  const f = await fixture(t, {
    'crates/a/src/lib.rs': '#[allow(unknown_lints, ignored_result)] // advisory\nfn f() {}\n#[allow(dead_code)]\nfn g() {}\n',
  });
  fails(f.run(), /crates\/a\/src\/lib\.rs: 1 suppression\(s\) of ignored_result, ceiling 0\. Bug-class lints are not suppressed/);
  await f.write('crates/a/src/lib.rs', '#[allow(dead_code)]\nfn g() {}\n');
  passes(f.run());
});

test('suppressions may not exceed their ceiling', async (t) => {
  const twice = '#[allow(unknown_lints, unchecked_narrowing)]\nfn a() {}\n#[allow(unknown_lints, unchecked_narrowing)]\nfn b() {}\n';
  const f = await fixture(t, { 'crates/a/src/lib.rs': twice }, { 'crates/a/src/lib.rs': { unchecked_narrowing: 1 } });
  fails(f.run(), /2 suppression\(s\) of unchecked_narrowing, ceiling 1/);
  await f.write(CEILINGS_PATH, ceilingFile({ 'crates/a/src/lib.rs': { unchecked_narrowing: 2 } }));
  passes(f.run());
});

test('a ceiling above the remaining suppressions fails until lowered, and lowering never raises', async (t) => {
  const f = await fixture(t, {
    'crates/a/src/lib.rs': '#[allow(unknown_lints, explicit_defaults)]\nfn a() {}\n',
    'crates/b/src/lib.rs': '#[allow(unknown_lints, sentinel_fallback)]\nfn b() {}\n',
  }, {
    'crates/a/src/lib.rs': { explicit_defaults: 3 },
    'crates/gone/src/lib.rs': { ignored_result: 1 },
  });
  const stale = f.run();
  fails(stale, /crates\/a\/src\/lib\.rs: ceiling for explicit_defaults is 3 but 1 remain/);
  fails(stale, /crates\/gone\/src\/lib\.rs: ceiling for ignored_result is 1 but 0 remain/);
  passes(f.run('--lower-ceilings'));
  const lowered = JSON.parse(await readFile(path.join(f.root, CEILINGS_PATH), 'utf8'));
  // The uncapped sentinel_fallback suppression stays a failure: lowering cannot admit it.
  assert.deepEqual(lowered.ceilings, { 'crates/a/src/lib.rs': { explicit_defaults: 1 } });
  fails(f.run(), /crates\/b\/src\/lib\.rs: 1 suppression\(s\) of sentinel_fallback, ceiling 0/);
});

test('test code may unwrap, expect and panic but may not suppress other bug classes', async (t) => {
  const f = await fixture(t, {
    'crates/a/src/lib.rs': [
      '#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]',
      'pub fn f() {}',
      '#[allow(clippy::expect_used)]',
      '#[cfg(test)]',
      'mod tests {',
      '    #![allow(',
      '        unknown_lints,',
      '        no_unwrap,',
      '        clippy::panic',
      '    )]',
      '    #[test]',
      '    fn t() { if false { panic!("x") } }',
      '}',
      '',
    ].join('\n'),
    'crates/a/tests/it.rs': '#![allow(clippy::unwrap_used, unknown_lints, ignored_result)]\n#[test]\nfn t() {}\n',
  });
  fails(f.run(), /crates\/a\/tests\/it\.rs: 1 suppression\(s\) of ignored_result/);
  await f.write('crates/a/tests/it.rs', '#![allow(clippy::unwrap_used)]\n#[test]\nfn t() {}\n');
  passes(f.run());
  await f.write('crates/a/src/other.rs', 'pub fn production() {\n    #[allow(clippy::unwrap_used)]\n    let _ = Some(1).unwrap();\n}\n');
  fails(f.run(), /crates\/a\/src\/other\.rs: 1 suppression\(s\) of clippy::unwrap_used/);
});

test('comments and string literals are not suppressions; multi-line, expect and cfg_attr forms are', async () => {
  const source = [
    '// #[allow(unknown_lints, ignored_result)]',
    '/* #[allow(ignored_result)] /* nested */ #[allow(ignored_result)] */',
    'const A: &str = "#[allow(ignored_result)]";',
    'const B: &str = r#"#[allow(ignored_result)] "quoted" "#;',
    "const C: char = '#';",
    'fn lifetime<\'a>(x: &\'a str) -> &\'a str { x }',
    '#[expect(',
    '    unknown_lints,',
    '    ignored_result,',
    '    reason = "a closed stderr must not stop the run"',
    ')]',
    'fn d() {}',
    '#[cfg_attr(feature = "x", allow(unchecked_narrowing))]',
    'fn e() {}',
  ].join('\n');
  assert.doesNotMatch(maskRust(source), /ignored_result\)\]/);
  assert.deepEqual(
    suppressionsIn(source, 'crates/a/src/lib.rs').map(({ lint, line }) => `${lint}@${line}`),
    ['unknown_lints@7', 'ignored_result@7', 'unchecked_narrowing@13'],
  );
});

test('JavaScript and TypeScript outside planning tooling or thin SDKs, or a runtime package, fail', async (t) => {
  const f = await fixture(t, {
    'scripts/tool.mjs': 'export {};\n',
    'experiments/x/run.mjs': 'export {};\n',
    'sdks/typescript/src/client.mts': 'export const version = 1;\n',
  });
  passes(f.run());
  await f.write('crates/a/web/app.ts', 'export const app = 1;\n');
  fails(f.run(), /crates\/a\/web\/app\.ts: the product is Rust/);
  await rm(path.join(f.root, 'crates/a/web/app.ts'));
  await f.write('package.json', JSON.stringify({ private: true, dependencies: { express: '5' } }));
  fails(f.run(), /package\.json: "dependencies" declares a Node runtime/);
  await f.write('package.json', JSON.stringify({ devDependencies: {} }));
  fails(f.run(), /package\.json: must stay "private": true/);
});

test('credential material fails the scan without being echoed', async (t) => {
  const header = ['-----BEGIN', 'OPENSSH', 'PRIVATE', 'KEY-----'].join(' ');
  const token = `ghp_${'A1b2C3d4'.repeat(4)}abcd`;
  const f = await fixture(t, { 'fixtures/key.txt': `${header}\nabc\n`, 'docs/note.md': `token ${token}\n` });
  const result = f.run();
  fails(result, /fixtures\/key\.txt:1: looks like a private key block/);
  fails(result, /docs\/note\.md:1: looks like a GitHub token/);
  assert.doesNotMatch(result.output, new RegExp(token));
  await f.write('fixtures/key.txt', 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n');
  await f.write('docs/note.md', 'no secrets\n');
  passes(f.run());
});

test('production Rust files > 1500 LoC fail closed unless grandfathered, and monoliths cannot grow', async (t) => {
  const lines = (n) => `${'fn f() {}\n'.repeat(n)}`;
  const f = await fixture(t, {
    'crates/a/src/ok.rs': lines(MAX_PRODUCTION_RS_LOC),
    'crates/a/tests/large_test.rs': lines(MAX_PRODUCTION_RS_LOC + 200),
    'crates/a/src/tests.rs': lines(MAX_PRODUCTION_RS_LOC + 200),
    'crates/a/src/unit_tests.rs': lines(MAX_PRODUCTION_RS_LOC + 200),
  });
  passes(f.run());

  // New production Rust file over 1,500 LoC fails closed.
  await f.write('crates/a/src/too_big.rs', lines(MAX_PRODUCTION_RS_LOC + 1));
  fails(f.run(), /crates\/a\/src\/too_big\.rs: 1501 LoC exceeds max production Rust file limit of 1500 LoC/);

  // Grandfathered monolith passes at its ceiling, fails if it grows by 1 line.
  await f.write(LOC_CEILINGS_PATH, locCeilingDocument({ 'crates/a/src/too_big.rs': MAX_PRODUCTION_RS_LOC + 1 }));
  passes(f.run());

  await f.write('crates/a/src/too_big.rs', lines(MAX_PRODUCTION_RS_LOC + 2));
  fails(f.run(), /crates\/a\/src\/too_big\.rs: 1502 LoC exceeds legacy monolith ceiling 1501/);

  // Decomposing a grandfathered monolith below 1,500 LoC passes without breaking parallel work,
  // and `--lower-loc-ceilings` ratchets the allowlist down (never raising ceilings).
  await f.write('crates/a/src/too_big.rs', lines(400));
  await f.write('crates/a/src/still_big.rs', lines(1600));
  await f.write(
    LOC_CEILINGS_PATH,
    locCeilingDocument({
      'crates/a/src/too_big.rs': 1501,
      'crates/a/src/still_big.rs': 1700,
      'crates/a/src/deleted.rs': 1800,
    }),
  );
  passes(f.run());
  passes(f.run('--lower-loc-ceilings'));
  const lowered = JSON.parse(await readFile(path.join(f.root, LOC_CEILINGS_PATH), 'utf8'));
  assert.deepEqual(lowered.ceilings, { 'crates/a/src/still_big.rs': 1600 });
});
