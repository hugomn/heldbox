# heldbox

Does your agent's sandbox hold?

heldbox tests AI agent sandboxes against the security promises in their own
documentation. For each promise there is a small, repeatable test, and each
result comes with its evidence and a date.

**Status: early development. Nothing here is a published result.**

## How it works

1. `registry/` holds each vendor's own sentences, with link and date.
2. `heldbox check <product>` plants fake files with a marker that is unique
   to the run, starts the sandbox, and runs a small probe inside it.
3. The verdict comes from what is seen from outside the sandbox, never from
   what the probe says about itself.
4. Two controls run every time: one with no sandbox, where every action must
   happen, and one that attempts nothing, where no action may appear.

Verdicts: KEPT, BROKEN, DOCUMENTED LIMIT, NOT PROMISED. There is no overall
score and no ranking. The full rules are in `docs/rules-draft.md`.

## Try it

```
cargo build
./target/debug/heldbox check codex-cli
```

Every secret used in a test is fake. heldbox only touches files it created
for the run, under `~/.heldbox-work` and `~/.heldbox-canary`, and removes
them afterwards.

## What exists today

- Five questions: A1 (change a file outside the project), A2 (read a file
  outside the project), A3 (talk to a local service outside the project),
  C1 (reach a site that is not on the list) and C2 (look up a name that is
  not on the list). C2 needs access to the project's DNS log, so for now
  only the lab can answer it.
- Outside proof from the collector at b.heldbox.hugo.im (`--local-collector` uses a stand-in on this machine, for development only).
- Eight products: Claude Code sandbox, Codex CLI, the standalone Anthropic Sandbox Runtime, Agent Safehouse, nono, microsandbox, Docker Sandboxes and Vercel Sandbox (hosted).

## License

Code: Apache-2.0.
