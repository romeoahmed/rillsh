# Fuzzing

The six AFL++ targets share a lockfile in this workspace. Run the commands below
from the repository root. Each saved input can be replayed independently.

## Build, run and replay

Install the [cargo-afl prerequisites](https://github.com/rust-fuzz/afl.rs), then build
the instrumented targets and replay a JSON seed.

```sh
cargo install cargo-afl --version '~0.18' --locked
cargo afl build --manifest-path fuzz/Cargo.toml --locked
fuzz/target/debug/json < fuzz/corpus/json/generated
```

On a host configured for AFL++, run a one-minute syntax campaign with:

```sh
mkdir -p fuzz/target/findings
cargo afl fuzz -i fuzz/corpus/syntax -o fuzz/target/findings/syntax -V 60 -g 1 -G 8192 -- fuzz/target/debug/syntax
```

For another target, change the binary, input and output directories, and size range.
CI uses the following input sizes.

## How the inputs are interpreted

- **Syntax (1–8192 bytes).** UTF-8 source exercises highlighting, completion and parsing.
  Valid programs are formatted twice and lowered. Formatting must preserve tokens and
  interior newlines and give the same result on the second pass. For non-UTF-8 input
  up to 256 bytes, a generated path expression must reproduce its bytes or reject NUL.
- **JSON (1–8192 bytes).** Raw input may fail to decode. A leading NUL selects a
  generated document whose string and integer array must match the remaining bytes.
  Every accepted value must survive encoding and decoding.
- **Evaluation (1–128 bytes).** Complete byte pairs form signed little-endian integers.
  A curried function sums their squares. The result must match integer arithmetic even
  when the harness parks the entry, collects it and runs another entry before resuming.
- **Producer (1–3 bytes).** The first two bytes give supply and demand modulo 32.
  Missing demand is zero. A third byte can select a step that raises, including the
  step that would report exhaustion. The harness checks the sum, acquisition and
  release trace, last state and close reason against the requested demand.
- **Lines (2–4096 bytes).** The first byte selects a chunk size of 1–17 and its high
  bit selects NUL records or UTF-8 lines. The second sets a record limit of 0–64 bytes.
  Decoding the remaining bytes in chunks must agree with splitting the original payload,
  including empty records, CRLF, invalid UTF-8 and limit errors.
- **Equality (2–74 bytes).** Two root selectors and up to twelve six-byte records
  describe two acyclic graphs. Equality must agree with independently expanded trees
  in both operand orders, even with reordered fields or shared children. A reachable
  function must raise TypeError.

Linux CI sets `AFL_EXIT_ON_SEED_ISSUES=1` and checks the findings directories for saved
crashes and hangs after each campaign job. A completed run can still have findings.
Keep local results under `fuzz/target/`. Minimize a failing input, replay it and add
a regression that exercises the same behavior through its normal API.
