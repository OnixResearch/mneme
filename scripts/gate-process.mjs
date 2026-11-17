// Process handling shared by the candidate-only native UI and installed-package
// gates.
//
// The verification runner starts each gate as the leader of its own process
// group and kills that whole group when the gate's deadline passes, so commands
// spawned here stay in the gate's group (never detached). A command with its own
// deadline is stopped together with every process it started, so nothing it
// launched outlives a gate that then reports its result.
import { spawn } from 'node:child_process';
import { statSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import path from 'node:path';

/** The status a gate exits with when its host lacks the gate's infrastructure. */
export const unavailableExitCode = 77;

const outputLimit = 3 * 1024 * 1024;
const terminationGraceMs = 2_000;

export function executableInPath(program, searchPath = process.env.PATH ?? '') {
  return searchPath.split(path.delimiter).some((directory) => {
    if (!directory) return false;
    try {
      const metadata = statSync(path.join(directory, program));
      return metadata.isFile() && (metadata.mode & 0o111) !== 0;
    } catch {
      return false;
    }
  });
}

/** Every descendant of `rootPid` according to /proc; none where /proc is absent. */
export async function descendantPids(rootPid) {
  let entries;
  try {
    entries = await readdir('/proc');
  } catch {
    return [];
  }
  const children = new Map();
  for (const entry of entries) {
    if (!/^\d+$/.test(entry)) continue;
    let stat;
    try {
      stat = await readFile(`/proc/${entry}/stat`, 'utf8');
    } catch {
      continue;
    }
    // "pid (comm) state ppid ...": comm may contain spaces and parentheses.
    const parent = Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[1]);
    if (!children.has(parent)) children.set(parent, []);
    children.get(parent).push(Number(entry));
  }
  const found = [];
  const pending = [rootPid];
  while (pending.length > 0) {
    for (const child of children.get(pending.pop()) ?? []) {
      found.push(child);
      pending.push(child);
    }
  }
  return found;
}

function signalAll(pids, signal) {
  for (const pid of pids) {
    try {
      process.kill(pid, signal);
    } catch {
      // The process already exited.
    }
  }
}

/**
 * Stop `child` and everything it started: SIGTERM first, so programs such as
 * Xvfb can remove their lock files, then SIGKILL whatever is left. The tree is
 * captured before the first signal because descendants are reparented once
 * their parent exits.
 */
async function stopTree(child) {
  const pids = [...(await descendantPids(child.pid)), child.pid];
  signalAll(pids, 'SIGTERM');
  setTimeout(() => signalAll(pids, 'SIGKILL'), terminationGraceMs).unref();
}

/**
 * Run a command with bounded output. With `timeoutMs` null the deadline is the
 * verification runner's; otherwise the command's whole process tree is stopped
 * when its own deadline passes. A rejection carries the captured `result`.
 */
export function runCommand(program, args, { cwd, env = process.env, timeoutMs = null } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(program, args, { cwd, env, stdio: ['ignore', 'pipe', 'pipe'] });
    const stdout = [];
    const stderr = [];
    let captured = 0;
    let stopReason = null;
    const stop = (reason) => {
      if (stopReason) return;
      stopReason = reason;
      stopTree(child).catch(() => child.kill('SIGKILL'));
    };
    const timer = timeoutMs === null ? null : setTimeout(() => stop('timed out'), timeoutMs);
    const capture = (chunks) => (chunk) => {
      if (chunk.length > outputLimit - captured) {
        stop('output limit');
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
      if (stopReason || code !== 0 || signal) {
        const error = new Error(
          `${program} ${args.join(' ')} failed (${stopReason ?? `exit ${code ?? signal}`}):\n${result.stderr}${result.stdout}`,
        );
        error.result = result;
        reject(error);
      } else {
        resolve(result);
      }
    });
  });
}
