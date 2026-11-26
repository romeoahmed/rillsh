# Rill Shell

Rill is a functional shell for Linux and macOS. Use `|` to connect external
processes and `|>` to pass a value to a function. For example, this pipeline prints
`[1,2,3]`:

```rill
stream plan { ^printf "%s\n" "3" "1" "2" }
  |> lines
  |> map parse_int
  |> sort_by identity
  |> to_json
  |> write_bytes
```

`printf` writes bytes. `lines` decodes them into a stream of strings, and `map`
parses each string as an integer. `sort_by` collects and sorts the integers before
`to_json` encodes the list for stdout.

Rill is under development and uses its own syntax. Run existing POSIX shell scripts
with their usual interpreter.

## Build and try

Build with current stable Rust and start the interactive shell from the checkout.

```sh
cargo build --release --locked
target/release/rillsh
```

At the prompt, enter `[1, 2, 3] |> sum` to see `6`. A script writes output explicitly.
From your current shell, try the same calculation or save a script that prints its
first argument:

```sh
target/release/rillsh -c 'print (string ([1, 2, 3] |> sum))'
printf '%s\n' 'print (decode_utf8 (args ())[0])' > example.rill
target/release/rillsh example.rill "hello world"
```

Use `--check FILE` to validate source or `--format FILE` to print formatted source.
Both accept stdin as well. To install the shell, run
`cargo install --path crates/rillsh --locked`. The executable includes the standard
library.

## A small tour

An external command starts with `^`. A quoted word or scalar substitution supplies
one argument, including any spaces. A process pipe connects stdout to the next
stage's stdin.

```rill
let message = "hello world"
^printf "%s\n" $message | ^cat
```

Function calls use whitespace. Applying the first argument of a two-parameter
function returns a function that takes the second argument.

```rill
fn larger_than limit value = value > limit
let total = [128, 1024, 4096] |> filter (larger_than 1000) |> sum
print (string total + " bytes")
```

This prints `5120 bytes`. The filter calls `larger_than 1000` on each value.

A plan saves the evaluated arguments of a pipeline. Here `run` writes the greeting
to the terminal and checks the exit status. `capture` launches a second job and
returns its stdout, stderr and report. The last two lines write the captured bytes
and check that job's status.

```rill
let greeting = plan { ^printf "%s\n" "hello" }
run greeting
let output = capture greeting
write_bytes output.stdout
check output.report
```

At the prompt, leave `|` or `|>` at the end of a line to continue a pipeline. In
the rich editor, Alt-Enter inserts a newline and Tab offers completions.
Enter `print (help map)` to read the function's signature and documentation on separate lines.

## Reference

| To learn about                                                 | Read                                                              |
| -------------------------------------------------------------- | ----------------------------------------------------------------- |
| Values, functions, patterns and imports                        | [Language](docs/language.md)                                      |
| Arguments, redirection, exit status and stream cleanup         | [Execution](docs/execution.md)                                    |
| Starting the shell, editing a command and recalling history    | [Interaction](docs/interaction.md)                                |
| Executable lookup, native paths, storage and terminal settings | [Platform](docs/platform.md)                                      |
| Crates, the evaluator and ownership of Unix resources          | [Architecture](docs/architecture.md)                              |
| Building, testing and measuring changes                        | [Development](docs/development.md) and [Testing](docs/testing.md) |
| Standards and upstream documentation                           | [References](docs/references.md)                                  |

## Develop and contribute

Run the [quality gate](docs/development.md#quality-gate) before submitting a change.
For a bug report, include a small reproducer, the expected and observed behavior,
the platform and the Rust version. Remove personal paths and sensitive environment
data. [AGENTS.md](AGENTS.md) summarizes the repository conventions.

## License

[MIT](LICENSE). Dependencies retain their upstream licenses.
