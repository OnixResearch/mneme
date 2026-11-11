#!/usr/bin/env node
// Compare Scryer and SWI on the bounded positive-profile conformance probes.
// Usage: node scripts/prolog-engine-conformance.mjs <scryer-binary> <swi-binary>

import { spawnSync } from "node:child_process";

const [scryer, swi] = process.argv.slice(2);
if (!scryer || !swi) {
  console.error("usage: prolog-engine-conformance.mjs <scryer> <swi>");
  process.exit(2);
}

function run(command, args, timeout = 1500) {
  const result = spawnSync(command, args, {
    encoding: "utf8",
    timeout,
    maxBuffer: 64 * 1024,
  });
  return {
    status: result.status,
    signal: result.signal,
    stdout: (result.stdout ?? "").trim(),
    stderr: (result.stderr ?? "").trim(),
  };
}

const cases = [
  {
    name: "bounded-query",
    scryerGoal:
      'use_module(library(lists)), (member(X,[a,b,c]), write(X), nl, fail ; true), halt',
    swiGoal: '(member(X,[a,b,c]), write(X), nl, fail ; true), halt',
    timeout: 1500,
  },
  {
    name: "cancellation",
    scryerGoal: "repeat, fail",
    swiGoal: "repeat, fail",
    timeout: 1000,
  },
  {
    name: "finite-term",
    scryerGoal:
      "X = f(X), (acyclic_term(X) -> write(acyclic) ; write(cyclic)), nl, halt",
    swiGoal:
      "X = f(X), (acyclic_term(X) -> write(acyclic) ; write(cyclic)), nl, halt",
    timeout: 1000,
  },
  {
    name: "provenance",
    scryerGoal:
      "assertz(p(a)), assertz(p(b)), clause(p(X), B), write(X), write(-), write(B), nl, fail ; halt",
    swiGoal:
      "assertz(p(a)), assertz(p(b)), clause(p(X), B), write(X), write(-), write(B), nl, fail ; halt",
    timeout: 1000,
  },
];

const engine = (command, kind) => {
  const wrapper =
    kind === "scryer"
      ? (goal) => ["-f", "--no-add-history", "-g", goal]
      : (goal) => ["-q", "-g", goal, "-t", "halt"];
  const results = {};
  for (const c of cases) {
    results[c.name] = run(command, wrapper(c[kind === "scryer" ? "scryerGoal" : "swiGoal"]), c.timeout);
  }
  return results;
};

console.log(
  JSON.stringify(
    {
      format: "mneme.prolog-engine-conformance",
      version: 1,
      scryer,
      swi,
      results: {
        scryer: engine(scryer, "scryer"),
        swi: engine(swi, "swi"),
      },
    },
    null,
    2,
  ),
);
