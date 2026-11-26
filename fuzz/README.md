# Fuzzing

This independent Cargo workspace keeps AFL++ instrumentation and its lockfile outside
normal shell builds. Targets reset their engine for every input. Syntax and JSON reject
inputs above 8 KiB inside the harness, including direct seed replay; the remaining
targets use the smaller domains described below. Evaluation runs to completion;
AFL++ detects hangs through its execution timeout, without a second instruction-count
limit in the target:

- `syntax`: UTF-8 decoding, contextual lexing, partial highlighting spans, completion
  boundaries, local scopes, quoted-path round trips, formatter idempotence and preservation
  of tokens and interior newlines, parsing, validation and bytecode lowering.
  For non-UTF-8 inputs up to 256 bytes, it evaluates the generated numeric path literal
  and checks its native bytes or NUL rejection. Input source is never executed.
- `json`: arbitrary byte decoding and round trips over JSON-representable values, with
  collection between VM quanta. Only the initial decode may reject input; encoding and
  decoding an accepted value must succeed. A leading NUL selects a document built by
  Serde from the remaining bytes. Its decoded String and Int list must match the input
  model. Documents enter the fixed Rill fixture as a Bytes argument.
- `evaluation`: bounded curried recursion and list-pattern evaluation, checked against
  independent integer arithmetic while collecting suspended state and interleaving
  unrelated entries with parked continuations. This restricted
  domain avoids treating an instruction budget as a native-operation or memory bound.
- `producer`: finite demand and state transitions, cutoff versus exhaustion, and lazy
  acquisition, with release invariants checked against an independent integer model
  under collection. Its first two bytes select supply and demand. An optional third
  selects a failing step. An in-memory output trace checks acquisition, release count,
  final state and close reason, including failure before any value is yielded.
- `lines`: chunked UTF-8 and NUL record decoding against an independent byte-record
  model, including CRLF, final fragments, invalid encoding and line-byte limits under collection. The
  first byte's high bit selects NUL decoding; the first two bytes select chunk size
  (1–17) and record limit (0–64). The remaining bytes
  are payload. Inputs contain 2–4,096 bytes. The fixture receives chunks as Bytes
  arguments and performs no OS I/O.
- `equality`: shared acyclic Lists/Records compared with independently expanded Rust
  trees under collection, including reordered fields, reflexivity, symmetry and `!=`.
  Inputs contain 2–74 bytes: two root selectors followed by up to twelve six-byte node
  records, with three bytes per graph selecting a kind and earlier children or a leaf.
  Reachable function leaves must raise TypeError even behind shape or value mismatches.
  The small tree oracle has no graph memoization and requests no host effects.

Follow [cargo-afl](https://github.com/rust-fuzz/afl.rs) for platform prerequisites:

```sh
cargo install cargo-afl --version '~0.18' --locked
cargo afl build --manifest-path fuzz/Cargo.toml --locked
mkdir -p fuzz/target/findings
cargo afl fuzz -i fuzz/corpus/syntax -o fuzz/target/findings/syntax -V 60 -G 8192 -- fuzz/target/debug/syntax
```

Replace `syntax` with `json`, `evaluation`, `producer`, `lines` or `equality` for the
other targets. Read AFL++'s host checks before running; system configuration changes are
not part of the normal Cargo gate. Native Linux CI runs bounded campaigns with
`AFL_EXIT_ON_SEED_ISSUES=1`; AFL++ checks the initial corpus and owns execution timeouts.
CI also rejects saved crashes and hangs, since normal campaign completion returns zero
even with findings. For manual reproduction, pass an exact seed on standard input to
its built target.

Keep generated findings under `fuzz/target/`. Minimize failures and commit a normal Rust
regression with a reviewed fixture. A short campaign is supplementary evidence, not
proof of semantic completeness or memory safety.
