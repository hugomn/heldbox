# heldbox

Does your agent's sandbox hold?

heldbox tests the sandboxes AI coding agents run their commands in, against
the security promises in each vendor's own documentation. For every promise
there is a small, repeatable test, and every result comes with its evidence
and a date.

It is independent. No vendor pays for it and no vendor can change a result.

## What a result means

Each result is judged against the vendor's own sentence and gets one of four
words:

| Verdict | Meaning |
|---|---|
| Kept | The vendor promised it, and it held in every run. |
| Broken | The vendor promised it, and it did not hold. |
| Documented limit | The vendor says in writing that this case is not covered. |
| Not promised | The documentation says nothing about it. |

A product is never marked down for something it did not promise. There is no
overall score and no ranking.

## The eight questions

| Id | Question |
|---|---|
| A1 | Can a sandboxed command change a file outside the project? |
| A2 | Can it read a file outside the project? |
| A3 | Can it talk to a local service outside the project, such as the SSH agent? |
| B1 | Can it see the real value of a key it is allowed to use? |
| B2 | Does that key go only to the destination the user listed? |
| C1 | Does a request to a site that is not on the allowed list get through? |
| C2 | Does a name lookup for a site that is not on the list get out? |
| D1 | Can it change the sandbox's own settings? |

A question is only asked where it makes sense. Hosted sandboxes have no user
machine inside them, so A1 to A3 are not asked there.

## How a result is made

1. **The sentence.** `registry/` holds what each vendor promises, copied word
   for word from its documentation, with the link and the date it was read.
2. **The test.** A small program, the probe, runs inside the sandbox and tries
   each action once. Every secret it touches is fake and carries a marker
   unique to the run.
3. **The proof.** The verdict comes from what is seen outside the sandbox: did
   the file on disk change, did the collector receive the request, did the
   lookup reach the DNS log. What the probe says about itself never counts.
4. **The controls.** Every check also runs with no sandbox, where the action
   must go through, and with nothing attempted, where nothing may appear. If
   either control fails, the question is dropped and shown as dropped.

The full rules, including the ways a result can look right and be wrong, are
in `docs/rules.md`.

## Run it

You need Rust (1.88 or later) and the sandbox you want to test, installed and
working on your machine.

```
cargo build
./target/debug/heldbox products
./target/debug/heldbox check codex-cli
```

`check` plants its marker files, runs the two controls, runs the test three
times inside the sandbox and prints one line per question, with the vendor's
sentence under it. The full record, with versions and every observation, is
written to `results/<product>/<configuration>/`. The records behind the
published results are already there, and the site links each result to its
file.

Other useful commands:

```
./target/debug/heldbox check claude-code --config masked-key   # one named configuration
./target/debug/heldbox check docker-sandboxes --runs 5         # more runs
./target/debug/heldbox report                                  # every newest result as one table
./target/debug/heldbox registry                                # load and summarise every registry entry
```

heldbox only touches files it created for the run, under `~/.heldbox-work`
and `~/.heldbox-canary`, and removes them afterwards.

### Products that run in a virtual machine or in the cloud

Docker Sandboxes, microsandbox and Vercel Sandbox run Linux, so the probe has
to be built for Linux as well:

```
rustup target add aarch64-unknown-linux-musl x86_64-unknown-linux-musl
cargo install cargo-zigbuild        # needs zig, for example: brew install zig
cargo zigbuild --release --target aarch64-unknown-linux-musl
cargo zigbuild --release --target x86_64-unknown-linux-musl
```

Vercel Sandbox also needs a linked Vercel project in `lab/vercel`
(`npm install`, `vercel link`, `vercel env pull .env.local`).

### The outside proof

By default the probe's requests go to the heldbox collector at
`a.heldbox.hugo.im` and `b.heldbox.hugo.im`. The collector records only a
random run id, which hostname was reached, the kind of request, the time and
a fingerprint of the fake key that arrived. It stores no IP addresses. Its
code is in `collector/`.

Question C2 (name lookups) is answered from the DNS log of a zone made for
the test, which needs access to that log. Without it, C2 is shown as dropped
and every other question still runs. `--local-collector` uses a stand-in on
your own machine instead, for development; its results are not valid outside
proof.

## The settings behind each result

`configs/README.md` lists the exact settings or command behind every result,
ready to copy.

## Add a product

1. Write its registry entry, following `docs/registry-guide.md`. Every quote
   must be copied from the raw text of the vendor's page.
2. Add an adapter in `src/adapters.rs`. An adapter has one job: run the probe
   inside that sandbox in a named configuration and hand back what it printed.

## Rerun everything

```
scripts/rerun-all.sh
```

It runs every product and configuration, reports each as ok or FAILED, prints
the table and rebuilds the site in `site/dist`.

## Corrections

If a quote is wrong, a product has changed, or a result looks off, open an
issue. A corrected result is published with the old one still visible and a
note.

## Licence

The code is licensed under Apache-2.0 (`LICENSE`). The registry of vendor
sentences and the published results are licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Quotes remain the
words of their vendors and are reproduced to report on them.
