# Fuzzing

The Linux `fuzz` job in the [Rust workflow](../.github/workflows/rust.yml)
builds all six targets with the locked AFL driver and runs each for 30 seconds.
The job fails on faulty seeds, saved crashes or hangs. Its `fuzz-findings`
artifact contains queues, findings and AFL statistics for seven days.

## Replay a finding

On a host with the [cargo-afl prerequisites](https://github.com/rust-fuzz/afl.rs),
build from `fuzz/` and pass a saved input to its target on standard input.
The following commands replay the generated-document JSON seed.

```sh
afl=$(cargo pkgid --locked -p afl)
cargo install --locked "cargo-afl@${afl##*@}"
cargo afl build --locked
target/debug/json < corpus/json/generated
```

Keep a minimized finding as a regression through the affected public API.

## How the inputs are interpreted

- **Syntax (1–8192 bytes).** UTF-8 source exercises highlighting, completion and parsing.
  Local completions must match the typed prefix. A field query may return only its
  shadowing local receiver.
  Valid programs are formatted twice and lowered. Formatting must preserve tokens and
  interior newlines and give the same result on the second pass. For non-UTF-8 input
  up to 256 bytes, a generated path expression must reproduce its bytes or reject NUL.
- **JSON (1–8192 bytes).** Raw input may fail to decode. A leading NUL selects a
  generated document whose string and integer array must match the remaining bytes.
  Every accepted value must survive encoding and decoding.
- **Evaluation (1–128 bytes).** Complete byte pairs form signed little-endian integers.
  A curried function sums their squares. The result must match integer arithmetic even
  when the harness parks the entry, collects it and runs another entry before resuming.
- **Producer (1–4 bytes).** The first two bytes give supply and demand modulo 32.
  Missing demand is zero. A third byte can select a step that raises, including the
  step that would report exhaustion. An optional fourth byte selects 1–32 VM steps
  per quantum (default 16). The harness checks the sum, acquisition and
  release trace, last state and close reason against the requested demand.
- **Lines (2–4096 bytes).** The first byte selects a chunk size of 1–17 and its high
  bit selects NUL records or UTF-8 lines. The second sets a record limit of 0–64 bytes.
  Decoding the remaining bytes in chunks must agree with splitting the original payload,
  including empty records, CRLF, invalid UTF-8 and limit errors.
- **Equality (2–74 bytes).** Two root selectors and up to twelve six-byte records
  describe two acyclic graphs. Equality must agree with independently expanded trees
  in both operand orders, even with reordered fields or shared children. A reachable
  function must raise TypeError.
