# Testing

Choose the smallest test that observes the behavior a caller relies on. A unit test
can check how a decoder handles a final record. A CLI test can check that output
survives cancellation. Job control needs a real controlling terminal. Run the
[quality gate](development.md#quality-gate) for the complete workspace.

## Coverage boundaries

| Owner              | What to exercise                                                                                               |
| ------------------ | -------------------------------------------------------------------------------------------------------------- |
| `rill-syntax`      | Command and expression contexts, significant newlines, byte ranges, incomplete input and structural validation |
| `rill-runtime`     | Values, errors, partial application, nominal identity, binding publication, imports, GC and stream lifetimes   |
| `rill-system`      | Launch state, ordered redirects, native bytes, descriptor ownership and source readiness                       |
| `rill-editor`      | Parser-backed validation, completion origins, history persistence, highlighting and color                      |
| `rillsh`           | Real process pipelines, diagnostics, PTY editing, cancellation and stop/resume                                 |
| `tree-sitter-rill` | Corpus trees, query captures, agreement on shared syntax and incremental edits                                 |

Keep executable inputs in dedicated fixtures or test code. Use rustdoc examples for
public Rust APIs and check changed user-guide examples manually. A change in Markdown
layout or wording should never alter test coverage.

## Effects, resources and GC

Use temporary directories and give each subprocess its own cwd and environment.
Isolate process-wide signals and terminal state in a subprocess. PTY tests must
acquire a controlling terminal. Report a missing capability as a test environment
failure. Shut down workers, reap children and check the observable result.

Wait for a readiness message, a rendered prompt or a child state transition before
taking the next action. Use a deadline to detect lack of progress. A fixed sleep
alone cannot establish which side of a race won. Exercise failures at the boundary
that reports them, such as a closed peer, a failed launch or a callback that raises.

For producers, observe acquisition, yielded items, release count and final reason.
Include zero demand, failed acquisition, early cutoff and cancellation. In `flat_map`,
check that the active inner source closes before the next opens. For `merge`, keep one
input waiting while a peer becomes ready. Check order within each input and route each
error to its originating input.

Force collection while values are reachable only from a closure or a suspended
continuation. Resume it and check its value or effects. A reclamation test may compare
live object counts at equivalent checkpoints. Avoid depending on exact heap layouts,
descriptor numbers or a particular number of VM steps.

## Properties and diagnostics

Generate small valid inputs with Proptest strategies. Compare a shared Rill graph
with a list literal expanded by Rust, or compare a chunked decoder with a slice split
over the concatenated input. Include explicit empty, boundary and invalid cases.
Commit Proptest regression seeds so CI replays them. For a fixed bug, keep a test
with the minimized input and its expected result so it survives changes to the generator.

Use structured errors when kind, span or exit status is the contract. Use reviewed
Insta snapshots when the wording and layout matter, including Unicode columns,
original source locations, secondary cleanup errors and table layout. Review a changed
snapshot alongside its input with `cargo insta review`. Insta normalizes the final
newline, so use an exact byte or string assertion when line endings are significant.

Assert on the PTY screen and cursor for editing behavior. Accept a completion or
history match, observe the buffer, then submit it as a separate action. Run filename
suggestions through real commands to check the received argument bytes. For external
editing, cover saving by atomic replacement. For source inspection, use a fixture
with an observable effect and verify that checking or formatting leaves it untouched.

## Fuzzing and performance

The [fuzz workspace](../fuzz/README.md) describes each input domain, its oracle and
how to replay a seed. Keep a minimized finding as an ordinary regression where
possible.

Use the [Criterion workloads](development.md#measurements) for performance questions.
Record whether parsing, GC, setup and destruction are timed. Keep timing thresholds
out of correctness tests.
