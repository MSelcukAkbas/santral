---
name: delegate
description: Rules for giving work to background Claude workers on the user's other accounts (the santral delegate tool). Use when reading, research, tests, coding or a review would cost this session much quota, when several files or repositories must be scanned, or when the user says "işçiye ver", "dağıt", "işçi", "delegate", "give it to a worker".
---

# Giving work to background workers

You start workers; the user does not. The aim is to spare this account's quota and to work in parallel. Santral never runs a worker on the account you run on.

## Delegate or do it yourself

- **Delegate:** research over many files or repositories, tests with clear acceptance items, coding that makes them pass, reviewing a diff.
- **Do it yourself:** a small edit in one file, a decision with the user, anything you need within a minute. A worker starts without your context, so it has a cost too.

## Roles

| Role | Model | Effort | Does |
|---|---|---|---|
| researcher | haiku | low, medium, high | Finds and points, changes nothing. Works in folders without Git. The only one with web access. |
| tester | opus | always low | Writes failing tests from the accept items and commits them. |
| coder | sonnet | low, medium, high | Makes the tests pass. May not change the tests or their settings. |
| reviewer | opus | always low | Checks the diff against the accept items. |

## Writing the task

- `goal.what` and `goal.why` are clear, `accept` items are measurable.
- Put every `file:line` you already know into `known`, so the worker does not search again.
- `verify` is a Bash command that Santral runs itself. It must fail after the tester and pass after the coder. A command that cannot run (exit 127) proves nothing and is rejected.
- `scope.touch` holds test paths for a tester and source paths for a coder. Files outside it are reported as `out_of_scope`.

Prefer one call with a chain. You get one notice, when the chain ends or a step is not accepted:

```json
{ "role": "tester", "project": "C:/repos/app",
  "goal": { "what": "...", "why": "..." },
  "accept": ["..."], "verify": "npx jest cart",
  "scope": { "touch": ["tests/"] },
  "chain": [ { "role": "coder", "scope": { "touch": ["src/cart.ts"] } }, { "role": "reviewer" } ] }
```

## Results

- `delegate` returns a job id at once. Do not wait and do not poll: the result arrives on its own.
- Santral has already checked the commit, the test files and the verify command. Do not check them again.
- Not accepted: read `rejections`, then call `delegate` with `resume`, the same `role` and an `instruction`. The worker keeps its context and worktree, and a stopped chain goes on from there.
- To build on an accepted job without a chain, use `after`.
- Waiting jobs start on their own when an account is free. Do not cancel them unless the user asks.
- Use the `jobs` tool with an id only when you need the full list of findings.

## Cleaning up

A writing role works on branch `santral/<id>` in its own worktree. After merging, check `git -C <worktree> status`, then run `git worktree remove <worktree>` and `git worktree prune`. The branch stays. Installing dependencies in a worktree is refused because `node_modules` is linked to the main project.
