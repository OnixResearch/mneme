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
const terminationGraceMs = 500;
const terminationPollMs = 10;
const killDrainMs = 250;
const defaultStartupTimeoutMs = 10_000;

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/**
 * Return true when `pid` is gone (`ESRCH`) or already terminated in zombie/dead
 * state (`Z`/`X`/`x`) in `/proc/<pid>/stat`.
 */
export async function isProcessTerminated(pid) {
  try {
    process.kill(pid, 0);
  } catch (error) {
    return Boolean(error && error.code === 'ESRCH');
  }
  try {
    const stat = await readFile(`/proc/${pid}/stat`, 'utf8');
    const state = stat.slice(stat.lastIndexOf(')') + 2).split(' ')[0];
    return state === 'Z' || state === 'X' || state === 'x';
  } catch (error) {
    return Boolean(error && (error.code === 'ENOENT' || error.code === 'ESRCH'));
  }
}

async function waitForTermination(pids, maxWaitMs) {
  const deadline = Date.now() + maxWaitMs;
  let remaining = pids;
  while (remaining.length > 0) {
    const terminated = await Promise.all(remaining.map((pid) => isProcessTerminated(pid)));
    remaining = remaining.filter((_, index) => !terminated[index]);
    if (remaining.length === 0 || Date.now() >= deadline) break;
    await sleep(Math.min(terminationPollMs, Math.max(1, deadline - Date.now())));
  }
  return remaining;
}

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
 * Xvfb can remove their lock files, then poll briefly until descendants are
 * gone or zombie (`Z`) before escalating any survivors to SIGKILL. The tree is
 * captured before the first signal because descendants are reparented once
 * their parent exits.
 */
async function stopTree(child) {
  if (!child.pid) return;
  const pids = [...(await descendantPids(child.pid)), child.pid];
  signalAll(pids, 'SIGTERM');
  const survivors = await waitForTermination(pids, terminationGraceMs);
  if (survivors.length > 0) {
    signalAll(survivors, 'SIGKILL');
    await waitForTermination(survivors, killDrainMs);
  }
}

/**
 * Run a command with bounded output. With `timeoutMs` null the deadline is the
 * verification runner's; otherwise the command's whole process tree is stopped
 * when its own deadline passes. When `startTimeoutOnStdoutLine` is true, the
 * `timeoutMs` deadline is armed once stdout emits its first newline (bounded by
 * `startupTimeoutMs`). A rejection carries the captured `result`.
 */
export function runCommand(
  program,
  args,
  {
    cwd,
    env = process.env,
    timeoutMs = null,
    startTimeoutOnStdoutLine = false,
    startupTimeoutMs = defaultStartupTimeoutMs,
  } = {},
) {
  return new Promise((resolve, reject) => {
    const child = spawn(program, args, { cwd, env, stdio: ['ignore', 'pipe', 'pipe'] });
    const stdout = [];
    const stderr = [];
    let captured = 0;
    let stopReason = null;
    let stopPromise = null;
    let timer = null;
    let startupTimer = null;
    let deadlineArmed = false;
    const clearTimers = () => {
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
      if (startupTimer !== null) {
        clearTimeout(startupTimer);
        startupTimer = null;
      }
    };
    const stop = (reason) => {
      if (stopReason) return;
      stopReason = reason;
      clearTimers();
      stopPromise = stopTree(child).catch(() => {
        try {
          child.kill('SIGKILL');
        } catch {
          // The process already exited.
        }
      });
    };
    const armDeadline = () => {
      if (deadlineArmed || timeoutMs === null || stopReason) return;
      deadlineArmed = true;
      if (startupTimer !== null) {
        clearTimeout(startupTimer);
        startupTimer = null;
      }
      timer = setTimeout(() => stop('timed out'), timeoutMs);
    };
    if (timeoutMs !== null) {
      if (startTimeoutOnStdoutLine) {
        startupTimer = setTimeout(() => stop('timed out waiting for startup'), startupTimeoutMs);
      } else {
        armDeadline();
      }
    }
    const capture = (chunks, isStdout) => (chunk) => {
      if (chunk.length > outputLimit - captured) {
        stop('output limit');
        return;
      }
      captured += chunk.length;
      chunks.push(chunk);
      if (isStdout && startTimeoutOnStdoutLine && !deadlineArmed && chunk.includes(0x0a)) {
        armDeadline();
      }
    };
    child.stdout.on('data', capture(stdout, true));
    child.stderr.on('data', capture(stderr, false));
    child.once('error', (error) => {
      clearTimers();
      reject(error);
    });
    child.once('close', (code, signal) => {
      clearTimers();
      const finish = () => {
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
      };
      if (stopPromise) {
        stopPromise.finally(finish);
      } else {
        finish();
      }
    });
  });
}
