# Development

Run commands from the repository root. `rust-toolchain.toml` selects current stable
Rust with rustfmt and Clippy. The default Cargo member is `rillsh`, so `cargo run`
starts the CLI. Use `--workspace` for changes that affect other crates.

## Quality gate

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --release --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo bench --workspace --bench '*' --locked -- --test
```

During development, `cargo test -p rill-runtime --locked` exercises one crate.
The PTY tests create a pseudoterminal and assign it to a child as its controlling
terminal. Report which platform you ran them on. See the [testing guide](testing.md),
[grammar package](../crates/tree-sitter-rill/README.md) and [fuzz workspace](../fuzz/README.md)
for fixtures and additional checks.

Property and snapshot tests and their RNG/diff dependencies
use the optimization recommended by [Proptest](https://proptest-rs.github.io/proptest/proptest/tips-and-best-practices.html)
and [Insta](https://insta.rs/docs/quickstart/#optional-faster-runs). Project code retains
debug checks. Release and bench use Cargo defaults.

## Code and dependencies

Declare versions and local crate paths in `workspace.dependencies`. Enable features in
the crate that uses them. Check that crate on its own as well as in the workspace, since
feature unification can mask a missing declaration. Commit lockfiles and review licenses
when upgrading. The fuzz workspace has its own manifest and lockfile.

Workspace Clippy enables `all`, `pedantic` and `nursery`. Fix the cause of a finding.
For a demonstrated false positive, scope `#[expect]` to the affected item and give the
reason. Under `-D warnings`, an expectation that no longer matches a lint fails the build.

Use the system crate's safe interfaces for Unix operations. At its unsafe boundaries,
explain the preconditions the caller establishes, particularly for descriptor ownership
and the fresh launch helper. The PTY fixture has a separate async-signal-safe pre-exec
callback. [Architecture](architecture.md) describes GC roots, scheduling and cleanup.

## Measurements

Criterion workloads live in their owning crates. Their names identify the measured
boundary:

- Parsing includes grammar construction and AST release.
- Prepared VM, equality, constructor and record-pattern workloads use
  `iter_batched_ref` with `LargeInput` batches of isolated engines. Each selected
  workload checks its result once before timing. Setup and engine destruction are
  untimed. Source-to-result includes parsing, initialization and destruction.
- VM work includes quanta and GC pacing. Allocation workloads cover discarded cycles
  and scalar materialization.
- Stable sorting uses prepared integers with repeated keys and checks their order
  against Rust's stable sort. JSON encoding uses prepared records. The JSON round-trip
  workload includes data construction and decoding.
- Completion measures lexical context, local scope recovery or prepared metadata.
  CLI pipelines include startup, embedded modules, I/O and cleanup; filesystem setup
  is untimed.

For a short measurement:

```sh
cargo bench -p rillsh --bench pipelines --locked -- --sample-size 10 --warm-up-time 1 --measurement-time 2
```

Measure without concurrent builds, tests or fuzzing. Record compiler, profile, input and
sample settings under an ignored build directory. CI exercises every Criterion workload
in test mode. Collect performance baselines on a consistent host.

## Documentation

Write for the reader at the point of use. The README should get a new user to a
working command. Put observable rules in the language, execution or interaction
reference, and explain implementation invariants in architecture or next to the code.
Run changed examples against the shell. Executable test fixtures live with their tests.

Use `//!` to introduce a crate or module and `///` to describe an item's contract.
A caller needs to know who owns a resource, which errors it can report and what
happens if an operation is interrupted. Use intra-doc links for the next API call
and a runnable example when the order of calls matters. Keep ordinary `//` comments
for decisions whose reason is hard to recover from the code. Write in English and
keep host-specific setup in ignored build directories.

## CI

CI checks pull requests and pushes to `main`. Newer runs cancel superseded work.
Linux and macOS run Clippy, debug and release tests, benchmark smoke tests and an install
check outside the checkout. Linux also checks formatting and rustdoc.

The grammar and fuzz jobs install CLI versions from their respective Cargo lockfiles.
The [grammar gate](../crates/tree-sitter-rill/README.md#regenerate-and-verify) verifies
the generated parser. The [fuzz gate](../fuzz/README.md) runs all instrumented targets.
