# Fuzzing

This workspace builds six AFL++ targets with their own lockfile. Run the commands
below from the repository root. Each target starts with fresh evaluation state for
each input, so a saved seed can be replayed on its own.

## Build, run and replay

Install the [cargo-afl prerequisites](https://github.com/rust-fuzz/afl.rs), then build
the instrumented targets and run a one-minute syntax campaign.

```sh
cargo install cargo-afl --version '~0.18' --locked
cargo afl build --manifest-path fuzz/Cargo.toml --locked
mkdir -p fuzz/target/findings
cargo afl fuzz -i fuzz/corpus/syntax -o fuzz/target/findings/syntax -V 60 -g 1 -G 8192 -- fuzz/target/debug/syntax
```

To replay one input, pass its bytes on stdin to the matching binary.

```sh
fuzz/target/debug/json < fuzz/corpus/json/generated
```

For another campaign, change the target name, corpus, output directory and size range.
The table gives the input sizes used in CI. AFL++ enforces the execution timeout.

| Target       | Campaign input (bytes) | What constitutes a failure                                                                                                                 |
| ------------ | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `syntax`     | 1–8192                 | Invalid spans, a changed token or interior newline after formatting, a non-idempotent formatter, or a native path that fails to round-trip |
| `json`       | 1–8192                 | Decoded data differs from the generated model, or an accepted value changes when encoded and decoded again                                 |
| `evaluation` | 1–128                  | A curried recursive sum of squares disagrees with independent integer arithmetic after suspension and collection                           |
| `producer`   | 1–3                    | Acquisition, yielded sum, final state, release count or close reason disagrees with the demand model                                       |
| `lines`      | 2–4096                 | Decoded records or the error kind differ from splitting the original payload at its delimiters                                             |
| `equality`   | 2–74                   | Equality on shared Lists and Records disagrees with the expanded trees, or a reachable function fails to raise TypeError                   |

## How the inputs are interpreted

- **Syntax.** UTF-8 source exercises highlighting, completion spans, local scope,
  parsing, formatting and lowering. The harness never evaluates the supplied source.
  For non-UTF-8 inputs up to 256 bytes it evaluates a generated numeric path literal
  and checks the original bytes or the expected NUL error.
- **JSON.** Raw bytes enter a fixed program as a Bytes argument. A leading NUL selects
  a generated JSON array containing a string and a list of integers derived from the
  remaining bytes. The harness checks those payloads independently before round-tripping
  the result. Only raw input may fail the initial decode.
- **Evaluation.** Pairs of bytes form signed little-endian integers. Some inputs also
  park the running entry, collect its state and evaluate an unrelated entry before
  resuming the original calculation.
- **Producer.** The first two bytes select supply and demand. A third can select a step
  that raises. An in-memory output trace records acquisition and release, including
  failure before the first item and closing without any demand.
- **Lines.** The first byte selects a chunk size of 1–17 and its high bit selects NUL
  records instead of UTF-8 lines. The second sets a record limit of 0–64 bytes. The
  remaining bytes are split into chunks, preceded by an empty chunk. The oracle checks
  CRLF, unterminated records, invalid UTF-8 and limit failures under collection.
- **Equality.** Two root selectors and up to twelve six-byte node records describe a
  pair of acyclic graphs. Each node refers only to earlier children. The expanded-tree
  oracle also checks reordered fields, symmetry, reflexivity and inequality.

Linux CI sets `AFL_EXIT_ON_SEED_ISSUES=1` and checks the findings directories for saved
crashes and hangs after each campaign job. A completed run can still have findings.
Keep local results under `fuzz/target/`. Minimize a failing input, replay it and add
a regression that exercises the same behavior through its normal API.
