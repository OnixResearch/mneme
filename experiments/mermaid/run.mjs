#!/usr/bin/env node
// Measurement runner for Mneme issue #65. It executes only the two pinned
// native backends below; it never runs an upstream helper, test script or
// browser. Every backend call is wrapped in an external timeout, a CPU limit
// and an address-space limit, so the engine's own byte cap is not the only
// boundary.
//
// Usage:
//   node experiments/mermaid/run.mjs \
//     --merman-bin /tmp/mermaid-eval/target/release/merman-cli \
//     --pele-bin /tmp/mermaid-eval/target/release/pele-harness \
//     --merman-src /tmp/mermaid-eval/merman \
//     --pele-src /tmp/mermaid-eval/pele-rs \
//     --out /tmp/mermaid-eval/mermaid-report.json \
//     --cutoff-probe

import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const casePath = path.join(root, 'experiments/mermaid/cases.json');
const defaultTimeoutMs = 5000;
const defaultMemoryMiB = 1024;
const defaultRepetitions = 2;
const maxOutputBytes = 64 * 1024 * 1024;

function usage(message) {
  if (message) console.error(`error: ${message}`);
  console.error(
    'usage: node experiments/mermaid/run.mjs --merman-bin PATH --pele-bin PATH ' +
      '[--merman-src DIR] [--pele-src DIR] [--out PATH] [--save-svg DIR] ' +
      '[--timeout-ms MS] [--memory-mib MiB] [--repetitions N] [--cutoff-probe]',
  );
  process.exit(2);
}

function parseArguments(argv) {
  const options = {
    out: 'mermaid-report.json',
    timeoutMs: defaultTimeoutMs,
    memoryMiB: defaultMemoryMiB,
    repetitions: defaultRepetitions,
    saveSvg: null,
    cutoffProbe: false,
    mermanSrc: null,
    peleSrc: null,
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
      case '--merman-bin': options.mermanBin = value(); break;
      case '--pele-bin': options.peleBin = value(); break;
      case '--merman-src': options.mermanSrc = value(); break;
      case '--pele-src': options.peleSrc = value(); break;
      case '--out': options.out = value(); break;
      case '--save-svg': options.saveSvg = value(); break;
      case '--timeout-ms': options.timeoutMs = positiveInteger(value(), key); break;
      case '--memory-mib': options.memoryMiB = positiveInteger(value(), key); break;
      case '--repetitions': options.repetitions = positiveInteger(value(), key); break;
      case '--cutoff-probe': options.cutoffProbe = true; break;
      case '--help': usage(); break;
      default: usage(`unknown argument ${argument}`);
    }
  }
  if (!options.mermanBin || !options.peleBin) usage('both --merman-bin and --pele-bin are required');
  return options;
}

function positiveInteger(value, name) {
  const parsed = Number(value);
  if (!Number.isSafeInteger(parsed) || parsed <= 0) usage(`${name} must be a positive integer`);
  return parsed;
}

function sha256(bytes) {
  return createHash('sha256').update(bytes).digest('hex');
}

async function fileSha256(file) {
  return sha256(await readFile(file));
}

function firstLine(bytes) {
  const text = Buffer.isBuffer(bytes) ? bytes.toString('utf8') : String(bytes ?? '');
  return text.split(/\r?\n/).map((line) => line.trim()).find((line) => line.length > 0) ?? null;
}

function truncate(value, limit) {
  if (value === null || value === undefined) return value;
  return value.length > limit ? `${value.slice(0, limit)}...` : value;
}

function physicalLines(source) {
  if (source.length === 0) return 0;
  const lines = source.split('\n');
  return lines.length - (source.endsWith('\n') ? 1 : 0);
}

function generatedSource(generator) {
  const header = 'flowchart TD\n%% ';
  const edge = '\nA --> B\n';
  switch (generator.kind) {
    case 'source-bytes':
    case 'upstream-source-bytes': {
      if (generator.bytes <= header.length + edge.length) throw new Error('byte case is too small');
      const source =
        header + 'x'.repeat(generator.bytes - header.length - edge.length) + edge;
      if (Buffer.byteLength(source) !== generator.bytes) throw new Error('byte case changed size');
      return source;
    }
    case 'lines': {
      if (generator.lines < 2) throw new Error('line case is too small');
      const source =
        'flowchart TD\n' + '%% pad\n'.repeat(generator.lines - 2) + 'A --> B\n';
      if (physicalLines(source) !== generator.lines) throw new Error('line case changed size');
      return source;
    }
    case 'nodes': {
      const lines = ['flowchart TD'];
      for (let index = 0; index + 1 < generator.nodes; index += 1) {
        lines.push(`A${index}-->A${index + 1}`);
      }
      return lines.join('\n');
    }
    case 'events': {
      const lines = ['sequenceDiagram'];
      for (let index = 0; index < generator.events; index += 1) lines.push(`A->>B: m${index}`);
      return lines.join('\n');
    }
    case 'participants': {
      const lines = ['sequenceDiagram'];
      for (let index = 0; index < generator.participants; index += 1) {
        lines.push(`participant P${index}`);
      }
      lines.push('P0->>P1: hi');
      return lines.join('\n');
    }
    case 'label-bytes':
      return `flowchart TD\nA[${'x'.repeat(generator.bytes)}] --> B`;
    default:
      throw new Error(`unknown generator ${generator.kind}`);
  }
}

function loadCases(document) {
  if (document.format !== 'mneme.mermaid-experiment-cases' || document.version !== 1) {
    throw new Error('unsupported cases file');
  }
  if (!Array.isArray(document.cases) || document.cases.length === 0) {
    throw new Error('cases file has no cases');
  }
  const seen = new Set();
  return document.cases.map((entry) => {
    if (!entry || typeof entry.id !== 'string' || !/^[a-z0-9-]+$/.test(entry.id)) {
      throw new Error('invalid case id');
    }
    if (seen.has(entry.id)) throw new Error(`duplicate case id ${entry.id}`);
    seen.add(entry.id);
    const source = entry.generate ? generatedSource(entry.generate) : entry.source;
    if (typeof source !== 'string') throw new Error(`case ${entry.id} has no source`);
    return {
      id: entry.id,
      category: entry.category,
      mneme: entry.mneme,
      source,
      bytes: Buffer.byteLength(source),
      lines: physicalLines(source),
      sourceSha256: sha256(source),
    };
  });
}

function resolveExecutable(explicit, names, label) {
  if (explicit) {
    if (!existsSync(explicit)) usage(`${label} not found at ${explicit}`);
    return explicit;
  }
  for (const name of names) {
    if (existsSync(name)) return name;
  }
  for (const directory of (process.env.PATH ?? '').split(path.delimiter)) {
    for (const name of names) {
      const candidate = path.join(directory, name);
      if (existsSync(candidate)) return candidate;
    }
  }
  return null;
}

function backendVersion(binary, args) {
  const result = spawnSync(binary, args, { encoding: 'utf8', timeout: 5000, maxBuffer: 1024 * 1024 });
  if (result.error || result.status !== 0) return null;
  return firstLine(result.stdout);
}

function mermanCapabilities(binary) {
  const result = spawnSync(binary, ['capabilities', '--json'], {
    encoding: 'utf8',
    timeout: 5000,
    maxBuffer: 8 * 1024 * 1024,
  });
  if (result.error || result.status !== 0) return null;
  try {
    const value = JSON.parse(result.stdout);
    return {
      compatibility: value.compatibility ?? null,
      diagramFamilies: value.diagram_families ?? null,
      outputs: value.outputs ?? null,
      capabilities: value.capabilities ?? null,
    };
  } catch {
    return null;
  }
}

function sourceRevision(directory) {
  if (!directory) return null;
  const result = spawnSync('git', ['-C', directory, 'rev-parse', 'HEAD'], {
    encoding: 'utf8',
    timeout: 5000,
  });
  return result.status === 0 ? result.stdout.trim() : null;
}

function markerReport(svg) {
  if (!svg) return null;
  const foreignObjects = (svg.match(/<foreignObject[\s>]/gi) ?? []).length;
  return {
    startsWithSvg: /^<svg[\s>]/i.test(svg),
    endsWithSvg: /<\/svg>\s*$/i.test(svg),
    scriptTag: /<script[\s>]/i.test(svg),
    javascriptUrl: /javascript:/i.test(svg),
    eventHandler: /\son[a-z]+\s*=/i.test(svg),
    foreignObjects,
    activeAnimation: /@keyframes|<animate[\s>]|<set[\s>]/i.test(svg),
    externalReference: /(?:href|xlink:href)="(?!data:|#)[^"]+"/i.test(svg),
  };
}

function classify({ exitCode, signal, timedOut, stdoutBytes, svgBytes, spawnError }) {
  if (spawnError) return 'spawn-error';
  if (timedOut || signal) return 'interrupted';
  if (exitCode === 0 && svgBytes > 0) return 'rendered';
  if (exitCode !== 0 && stdoutBytes === 0) return 'refused';
  if (exitCode !== 0 && stdoutBytes > 0) return 'partial-refusal';
  return 'empty-success';
}

function splitPeleOutput(stdout) {
  const newline = stdout.indexOf(0x0a);
  if (newline === -1) return { metadata: null, svg: null };
  const header = stdout.subarray(0, newline).toString('utf8');
  try {
    return { metadata: JSON.parse(header), svg: stdout.subarray(newline + 1) };
  } catch {
    return { metadata: null, svg: stdout.subarray(newline + 1) };
  }
}

async function runOnce(backend, source, options, workDirectory, captureSvg = false) {
  const rssFile = path.join(workDirectory, `rss-${process.pid}-${Math.random().toString(16).slice(2)}`);
  const timeoutSeconds = Math.max(0.001, options.timeoutMs / 1000);
  const cpuSeconds = Math.max(1, Math.ceil(options.timeoutMs / 1000)) + 2;
  const memoryBytes = options.memoryMiB * 1024 * 1024;
  const timeoutArgs = ['--signal=KILL', '--kill-after=1s', `${timeoutSeconds}s`];
  const limitArgs = [`--as=${memoryBytes}`, `--cpu=${cpuSeconds}`, '--nofile=256', '--'];
  const command = [options.timeoutBin, ...timeoutArgs, backend.binary, ...backend.args];
  const wrapped = options.prlimitBin
    ? [options.prlimitBin, ...limitArgs, ...command]
    : command;
  const finalCommand = options.timeBin
    ? [options.timeBin, '-f', '%M', '-o', rssFile, ...wrapped]
    : wrapped;
  const started = process.hrtime.bigint();
  const result = spawnSync(finalCommand[0], finalCommand.slice(1), {
    input: source,
    encoding: null,
    timeout: options.timeoutMs + 5000,
    killSignal: 'SIGKILL',
    maxBuffer: maxOutputBytes,
    env: { ...process.env, ...backend.env },
    cwd: workDirectory,
  });
  const elapsedMs = Number(process.hrtime.bigint() - started) / 1_000_000;
  let maxRssKb = null;
  try {
    const lines = (await readFile(rssFile, 'utf8')).trim().split(/\r?\n/).reverse();
    const value = lines.find((line) => /^\d+$/.test(line));
    if (value) maxRssKb = Number(value);
  } catch {
    maxRssKb = null;
  } finally {
    await rm(rssFile, { force: true });
  }
  const stdout = Buffer.isBuffer(result.stdout) ? result.stdout : Buffer.alloc(0);
  const stderr = Buffer.isBuffer(result.stderr) ? result.stderr : Buffer.alloc(0);
  const signal = result.signal ?? null;
  const timedOut =
    result.error?.code === 'ETIMEDOUT' ||
    result.status === 124 ||
    result.status === 137 ||
    signal === 'SIGKILL';
  // Merman exits as soon as the declared source limit is exceeded, so a large
  // stdin write can end with EPIPE after the child has already refused. That is
  // an early refusal, not a harness spawn failure.
  const spawnError = result.error && result.error.code !== 'EPIPE' ? result.error : null;
  const split = backend.kind === 'pele' ? splitPeleOutput(stdout) : { metadata: null, svg: stdout };
  const svgBuffer = split.svg;
  const svg = svgBuffer ? svgBuffer.toString('utf8') : '';
  const stdoutBytes = stdout.length;
  const svgBytes = svgBuffer?.length ?? 0;
  const outcome = classify({
    exitCode: result.status,
    signal,
    timedOut,
    stdoutBytes,
    svgBytes,
    spawnError,
  });
  return {
    exitCode: result.status,
    signal,
    timedOut,
    elapsedMs,
    maxRssKb,
    stdoutBytes,
    svgBytes,
    svgSha256: svgBytes > 0 ? sha256(svgBuffer) : null,
    fullStdoutSha256: stdoutBytes > 0 ? sha256(stdout) : null,
    stderrBytes: stderr.length,
    stderrFirstLine: truncate(firstLine(stderr), 500),
    spawnError: spawnError ? spawnError.code ?? spawnError.message : null,
    stdinClosedEarly: result.error?.code === 'EPIPE',
    outcome,
    metadata: split.metadata,
    markers: markerReport(svg),
    svgText: captureSvg ? svg : undefined,
  };
}

function summarizeRuns(runs) {
  const outcomes = new Set(runs.map((run) => run.outcome));
  const svgHashes = new Set(runs.map((run) => run.svgSha256));
  const stderrLines = new Set(runs.map((run) => run.stderrFirstLine));
  return {
    outcome: outcomes.size === 1 ? runs[0].outcome : 'unstable',
    deterministic: outcomes.size === 1 && svgHashes.size === 1 && stderrLines.size === 1,
    distinctSvgHashes: svgHashes.size,
    distinctOutcomes: [...outcomes],
  };
}

function armDefinitions(options) {
  const merman = [
    'render',
    '-',
    '--resource-profile',
    'constrained',
    '--runtime',
    'deterministic',
    '--operation-timeout-ms',
    String(options.timeoutMs),
    '--output',
    '-',
  ];
  return [
    {
      id: 'merman-constrained',
      kind: 'merman',
      args: merman,
      env: {},
      description: 'Merman 0.10.0 constrained profile, deterministic SVG, parity pipeline.',
    },
    {
      id: 'merman-tight-source',
      kind: 'merman',
      args: [
        ...merman,
        '--resource-limit',
        'max_source_bytes=16384',
      ],
      env: {},
      description: 'Merman constrained profile plus the Mneme source-byte bound.',
    },
    {
      id: 'merman-tight-aggregate',
      kind: 'merman',
      args: [
        ...merman,
        '--resource-limit',
        'max_source_bytes=16384',
        '--resource-limit',
        'max_model_items=192',
      ],
      env: {},
      description: 'Merman source bound plus a 192-item aggregate ceiling (64 nodes + 128 edges), the loosest single item cap that admits Mneme-shaped flowcharts.',
    },
    {
      id: 'merman-tight-item64',
      kind: 'merman',
      args: [
        ...merman,
        '--resource-limit',
        'max_source_bytes=16384',
        '--resource-limit',
        'max_model_items=64',
      ],
      env: {},
      description: 'Probe showing a 64-item aggregate ceiling rejects diagrams Mneme admits (64 nodes plus edges).',
    },
    {
      id: 'merman-resvg-safe',
      kind: 'merman',
      args: [...merman, '--svg-pipeline', 'resvg-safe'],
      env: {},
      description: 'Merman constrained profile with the resvg-safe SVG consumer pipeline.',
    },
    {
      id: 'pele-default',
      kind: 'pele',
      args: [],
      env: {},
      description: 'pele-rs 0.3.0 with MetricsResources and its default 50,000-character source limit.',
    },
    {
      id: 'pele-fixed-clock',
      kind: 'pele',
      args: [],
      env: { PELE_FIXED_CLOCK: '1' },
      description: 'pele-rs with MetricsResources and a fixed host clock (1,700,000,000,000 ms).',
    },
    {
      id: 'pele-source-16k',
      kind: 'pele',
      args: [],
      env: { PELE_FIXED_CLOCK: '1', PELE_SOURCE_LIMIT: '16384' },
      description: 'pele-rs with the host source limit set to Mneme 16 KiB; item and line caps still host-side.',
    },
    {
      id: 'pele-transport-cap',
      kind: 'pele',
      args: [],
      env: { PELE_FIXED_CLOCK: '1', PELE_SOURCE_LIMIT: 'max' },
      description: 'pele-rs bounded entry point with a disabled Pele character limit, reaching the independent 16 MiB transport cap.',
      only: ['boundary-upstream-source-16mib', 'over-upstream-source-16mib'],
    },
  ];
}

async function cutoffProbe(options, cases, workDirectory) {
  const target = cases.find((entry) => entry.id === 'accepted-flowchart-shapes');
  const arms = armDefinitions(options).filter((arm) => ['merman-constrained', 'pele-default'].includes(arm.id));
  const probes = [];
  for (const arm of arms) {
    const backend = {
      kind: arm.kind,
      binary: arm.kind === 'merman' ? options.mermanBin : options.peleBin,
      args: arm.args,
      env: arm.env,
    };
    const run = await runOnce(backend, target.source, { ...options, timeoutMs: 1 }, workDirectory);
    probes.push({
      arm: arm.id,
      requestedTimeoutMs: 1,
      outcome: run.outcome,
      exitCode: run.exitCode,
      signal: run.signal,
      timedOut: run.timedOut,
      stderrFirstLine: run.stderrFirstLine,
      observedCutoff:
        run.timedOut || run.signal !== null || run.exitCode === 124 || run.exitCode === 137,
    });
  }
  return probes;
}

function commandDisplay(binary, args) {
  return [binary, ...args].map((value) => (/[\s"']/.test(value) ? JSON.stringify(value) : value)).join(' ');
}

async function main() {
  const options = parseArguments(process.argv.slice(2));
  options.timeoutBin = resolveExecutable(null, ['/usr/bin/timeout', '/bin/timeout', '/run/current-system/sw/bin/timeout'], 'timeout');
  options.prlimitBin = resolveExecutable(null, ['/usr/bin/prlimit', '/bin/prlimit', '/run/current-system/sw/bin/prlimit'], 'prlimit');
  options.timeBin = resolveExecutable(null, ['/usr/bin/time'], 'time');
  if (!options.timeoutBin) usage('timeout is required');
  if (!options.prlimitBin) usage('prlimit is required');
  const mermanStat = await stat(options.mermanBin);
  const peleStat = await stat(options.peleBin);
  if (!mermanStat.isFile() || !peleStat.isFile()) usage('backend binaries must be files');
  const caseBytes = await readFile(casePath);
  const cases = loadCases(JSON.parse(caseBytes.toString('utf8')));
  const workDirectory = await mkdtemp(path.join(tmpdir(), 'mneme-mermaid-'));
  const report = {
    format: 'mneme.mermaid-experiment-report',
    version: 1,
    generatedAt: new Date().toISOString(),
    host: {
      platform: process.platform,
      arch: process.arch,
      release: process.release.name,
      node: process.versions.node,
    },
    protocol: {
      caseFile: 'experiments/mermaid/cases.json',
      caseFileSha256: sha256(caseBytes),
      executedUpstreamScripts: false,
      browserUsed: false,
      backendIsolation: {
        timeoutBinary: options.timeoutBin,
        timeoutMs: options.timeoutMs,
        killAfter: '1s',
        prlimitBinary: options.prlimitBin,
        addressSpaceMiB: options.memoryMiB,
        cpuSeconds: Math.max(1, Math.ceil(options.timeoutMs / 1000)) + 2,
        nofile: 256,
        maxOutputBytes,
      },
      repetitions: options.repetitions,
    },
    cases: cases.map((entry) => ({
      id: entry.id,
      category: entry.category,
      mneme: entry.mneme,
      bytes: entry.bytes,
      lines: entry.lines,
      sourceSha256: entry.sourceSha256,
    })),
    backends: {
      merman: {
        binary: options.mermanBin,
        sha256: await fileSha256(options.mermanBin),
        version: backendVersion(options.mermanBin, ['--version']),
        capabilities: mermanCapabilities(options.mermanBin),
        sourceRevision: sourceRevision(options.mermanSrc),
      },
      pele: {
        binary: options.peleBin,
        sha256: await fileSha256(options.peleBin),
        sourceRevision: sourceRevision(options.peleSrc),
      },
    },
    arms: armDefinitions(options).map((arm) => ({
      id: arm.id,
      kind: arm.kind,
      description: arm.description,
      command:
        arm.kind === 'merman'
          ? commandDisplay(options.mermanBin, arm.args)
          : commandDisplay(options.peleBin, arm.args),
      environment: arm.env,
      cases: arm.only ?? 'all',
    })),
    results: [],
  };
  const saveRoot = options.saveSvg ? path.resolve(options.saveSvg) : null;
  if (saveRoot) await mkdir(saveRoot, { recursive: true });
  for (const entry of cases) {
    for (const arm of armDefinitions(options)) {
      if (arm.only && !arm.only.includes(entry.id)) continue;
      const backend = {
        kind: arm.kind,
        binary: arm.kind === 'merman' ? options.mermanBin : options.peleBin,
        args: arm.args,
        env: arm.env,
      };
      const runs = [];
      for (let repetition = 0; repetition < options.repetitions; repetition += 1) {
        runs.push(await runOnce(backend, entry.source, options, workDirectory, Boolean(saveRoot) && repetition === 0));
      }
      const summary = summarizeRuns(runs);
      if (saveRoot && runs[0].svgText) {
        await writeFile(path.join(saveRoot, `${entry.id}.${arm.id}.svg`), runs[0].svgText);
      }
      for (const run of runs) delete run.svgText;
      report.results.push({
        case: entry.id,
        arm: arm.id,
        outcome: summary.outcome,
        deterministic: summary.deterministic,
        distinctSvgHashes: summary.distinctSvgHashes,
        distinctOutcomes: summary.distinctOutcomes,
        runs,
      });
    }
  }
  if (options.cutoffProbe) report.cutoffProbes = await cutoffProbe(options, cases, workDirectory);
  const peleUpstream = report.results
    .flatMap((result) => result.runs)
    .map((run) => run.metadata?.upstream)
    .find((value) => typeof value === 'string');
  if (peleUpstream) report.backends.pele.upstreamRevision = peleUpstream;
  await mkdir(path.dirname(path.resolve(options.out)), { recursive: true });
  await writeFile(options.out, `${JSON.stringify(report, null, 2)}\n`);
  await rm(workDirectory, { recursive: true, force: true });
  const failures = report.results.filter(
    (result) => result.outcome === 'unstable' || result.outcome === 'partial-refusal' || !result.deterministic,
  );
  for (const result of report.results) {
    const run = result.runs[0];
    console.log(
      `${result.case.padEnd(34)} ${result.arm.padEnd(20)} ${result.outcome.padEnd(14)} ` +
        `det=${String(result.deterministic).padEnd(5)} exit=${String(run.exitCode).padEnd(4)} ` +
        `svg=${String(run.svgBytes).padEnd(7)} ms=${run.elapsedMs.toFixed(1).padEnd(8)} rssKb=${run.maxRssKb ?? '?'}`,
    );
  }
  if (report.cutoffProbes) {
    for (const probe of report.cutoffProbes) {
      console.log(`cutoff ${probe.arm.padEnd(20)} observed=${probe.observedCutoff} exit=${probe.exitCode} signal=${probe.signal}`);
    }
  }
  console.log(`wrote ${options.out}`);
  if (failures.length > 0) {
    console.error(`${failures.length} result(s) were unstable, partial, or non-deterministic`);
    process.exitCode = 1;
  }
}

main().catch((error) => {
  console.error(`error: ${error.stack ?? error.message}`);
  process.exit(2);
});
