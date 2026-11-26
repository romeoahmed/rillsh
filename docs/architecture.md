# Architecture

The syntax crate parses and validates each entry. The runtime lowers the resulting
syntax tree to bytecode and evaluates it inside a garbage-collected arena.
When evaluation needs the operating system, it yields an owned request to the session.
The [language](language.md), [execution](execution.md) and [interaction](interaction.md)
references describe what a user observes at these boundaries.

## Crates

```text
rillsh ── rill-runtime ── rill-syntax
  │             └─────── rill-system
  ├────── rill-system
  └────── rill-editor ─── rill-syntax

tree-sitter-rill          Independent editor grammar
```

| Crate              | Owns                                                                                                     |
| ------------------ | -------------------------------------------------------------------------------------------------------- |
| `rill-syntax`      | Logos contexts, Chumsky parsing, completeness, indexed ASTs, validation and byte spans                   |
| `rill-runtime`     | Lowering, bytecode, values, GC, modules, native primitives and stream continuations                      |
| `rill-system`      | Plans, launch snapshots, process groups, descriptors, transport, terminals and POSIX adapters            |
| `rill-editor`      | Reedline integration: validation, highlighting, completion, keys and native history                      |
| `rillsh`           | Scheduling, host effects, signals, notifications, supervised helpers and foreground suspension           |
| `tree-sitter-rill` | Generated incremental parser and queries for external tools; no execution or REPL completeness decisions |

The CLI links the syntax, runtime, system and editor crates into one executable.
External editors can use the Tree-sitter grammar independently. The independent `fuzz/` workspace builds instrumented targets separately.

The syntax and system crates have no dependency on the language heap. A native
operation checks language values when it builds a host request. Command arguments
cross that boundary as `CString`s, paths and redirects have explicit representations,
and open descriptors have owners. The editor receives owned metadata it can retain
after the next collection.

## Evaluation and GC

The lexer distinguishes command words from expression tokens before parsing begins.
During lowering, local reads become scope and slot indices, constants enter the code's
constant table, and each closure records the free bindings it needs. Applying one
argument matches its parameter pattern immediately. A partial application shares its
captured environment and earlier argument bindings. The final application allocates
slots for the call. Tail calls replace the current frame.

The arena root holds the active VM and all parked VMs. Frames, callback stacks and
stream actions remain reachable while an evaluation waits or another entry runs.
Mutation barriers let the collector trace changes to those graphs. At a yield, the
runtime leaves the arena mutation callback before running collection or handing a
request to the host.

The runtime charges backing allocations through `adjust_debt` and services the debt
with `collect_debt`. Sampled checks in allocating loops can end a quantum early.
Fuel and allocation debt give the coordinator opportunities to run. Neither provides
a deadline or a bound on the process's resident memory.

List suffixes share the original backing array, so matching `[head, ..tail]` can
advance through a List without repeatedly copying its tail. An `IndexMap` preserves
record field order. Nominal constructors can share the input Record when its fields
are already in declaration order. Record-rest patterns copy only unmatched fields
into the rest binding.

Equality first checks that all reachable values support comparison. This makes a
hidden function an error even if two records already differ at the first field.
Comparison then matches fields by name, checks nominal identity and uses union-find
to avoid repeatedly expanding shared graphs. Its work queue is traced between quanta.

JSON conversion, collection construction and stable sorting also retain traced state
and spend VM fuel. JSON keeps input offsets and traced encoding cursors across collection,
formatting error paths only on failure. Sorting uses the standard sorter for short runs
and checkpoints stable merges. Scalar primitives and retained-value accounting remain
synchronous; instruction fuel does not bound hashing, allocation or wall time.

Entry bindings publish transactionally. External effects take place as the entry runs.
Entries share a traced snapshot of the published bindings. Publication merges declarations
into the current map and copies it only when a parked entry still holds that snapshot.
Callback continuations share the module cache and the allocator for scope identities.
The active VM checks nominal names and publishes completed declarations.

## Modules

`include_str!` embeds the standard library. Native primitives provide representation
access, checked conversions, codecs and OS effects. Rill modules own composition,
curried interfaces and exports; the prelude selects public bindings.

Bundled imports need no filesystem base. File imports retain directory capabilities and
opened file identities across renames. Opening and reading are host requests; workers
are joined before results are discarded. Parsing and lowering remain synchronous CPU
work. Cached identities, cycle checks and busy suspended initializers prevent duplicate
initialization.

## Process launch and I/O

1. The coordinator takes the session directory and environment for the launch and
   applies each stage's overrides. It creates pipes and starts a helper for each stage.
2. The helpers join the process group, install their descriptors and apply redirects
   in order. Each reports readiness and waits at a gate. A terminal job also needs
   the coordinator to hand the controlling terminal to its group.
3. Once all stages are ready, the coordinator releases the gates. Each helper attempts
   `exec` and reports an OS error if it fails. This distinguishes launch failure from
   a program that successfully starts and exits with status 127.
4. The coordinator observes child state and drains any captured output. It retains
   the group leader's PID until cleanup can safely release the group. Failure during
   launch also requires closing endpoints and reaping children already started.

Tokio drives signals and readiness on a current-thread runtime. A blocking worker
receives owned `Send` data and must be joined once started. The `glob` helper instead
runs in a supervised process with the session directory. It returns NUL-delimited
native paths through the same capture and suspension machinery as an external job.

A source key identifies an entry in the host's generational resource table. A Rill
stream token records who may consume its graph. Transferring that token can leave
the same OS operation in progress. Reads report the index in the requested selection,
including when one source fails or reaches EOF. A nonblocking poll can also report
that all selected sources are pending.

### Inherited output

An evaluation caches one idle writer per output stream. Concurrent callbacks use
separate active helpers, returning completed writers to the cache and reaping surplus
helpers. The VM passes a shared `bytes::Bytes` payload to the host. The helper
acknowledges a frame after writing the payload to the inherited descriptor. A parked
writer retains its position in the frame so resumption cannot repeat a prefix.

Cancellation kills and reaps the helper. This avoids changing shared descriptor flags
or trapping a blocking thread behind pipe backpressure. Writers move with parked
evaluations and close before their owner finishes. Relayed terminal stderr uses the
same protocol. Explicit output remains byte-exact. Regular-file sinks use joined blocking workers;
started writes finish before suspension or closure. Byte sinks do not promise atomic
replacement or a hard cancellation deadline for filesystem I/O.

## Streams, cleanup and suspension

A stream token owns a source until it is consumed. Moving the source into a transform
invalidates aliases of the old token. Within the resulting graph each node has a
source, and pending actions carry the state they will need when resumed. For example,
a line decoder keeps its partial record, and `zip` keeps the elements already pulled
for its current tuple.

Producers run acquisition, step and release callbacks in a traced child scope. The
cleanup walk collects producers and host resources reachable from the graph. An error
in one release becomes a diagnostic and the remaining releases still run. GC reclaims
memory only. Sequential `flat_map` also tracks its current inner graph so that cutoff
can close it and the outer stream together.

Long-running statements periodically drop consumed stream tokens and closed producers
from the VM's cleanup lists. Frame checkpoints retain enough information to reject a
consumed token that is still reachable from a result or binding.

`zip` holds one tuple and pulls left to right. `merge` polls external readiness
round-robin while preserving per-input order. Each language callback retains a VM stack
and spends the enclosing quantum's fuel. Source reads, launches, capture, file work,
output and job waits yield to ready peers. Generational operation keys route replies
and failures through nested merges. Foreground operations share one terminal lease.

A completed callback transfers its resource bookkeeping to its owner. On cutoff the
coordinator cancels abandoned I/O before release can race it. Release callbacks that
have already started run to completion. After `Engine::interrupt` or `Engine::finish`
starts cleanup, the session continues to step the VM and service host requests.

On an interactive stop, the session observes its owned process groups stop or exit
before returning to the prompt. It parks the VM in the arena and saves the matching
source table, writers, deferred operations and pending reply or wait under the same
job ID. A partial capture or launch can then resume from where it stopped. `fg` parks
its caller while the selected evaluation runs, then delivers the result directly to
the caller inside the arena.

## Editor boundary

Reedline reads and repaints the buffer. Rill's validator parses it with the execution
parser. On submission, the editor can hand the cached AST to the evaluator if the
source still matches exactly. Highlighting can use the valid token prefix even while
a quote or expression is unfinished.

For name completion the syntax crate places a placeholder expression at the cursor
and resolves the surrounding lexical scope. For filesystem completion the coordinator
starts a supervised helper with a deadline and bounded results. Each pending request
and each completed suggestion list belongs to one buffer and cursor position. A new
origin discards that state. Starting a new entry replaces the completer so old results
cannot cross a binding publication.

Plain input uses a cancellable reader and the same parser. Cancellation ends the display
line before a fresh prompt; editing suspension restores modes and retains the buffer.
Native history and editor limits are specified in [interaction](interaction.md).
