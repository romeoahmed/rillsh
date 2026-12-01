# Execution

A command can run immediately, become a reusable plan, or supply bytes to a Rill
pipeline. To choose how to launch it, see [Execution functions](#execution-functions).
To interpret a pipeline's exit status, see [Job states and completion](#job-states-and-completion).
For lazy input, start with [Stream ownership and scopes](#stream-ownership-and-scopes).

## Plans, jobs, reports, and streams

| Rill value | What it represents                                                             | Lifetime                                            |
| ---------- | ------------------------------------------------------------------------------ | --------------------------------------------------- |
| JobPlan    | Evaluated arguments, redirects and per-stage policies for an external pipeline | Reusable across launches                            |
| Job        | A session handle for an external job or a suspended evaluation                 | The session retains the job and its status          |
| JobReport  | Immutable completion data for every stage of a pipeline                        | Can be retained after the children have been reaped |
| Stream     | A handle that grants one consumer the right to pull items                      | Bound to its execution scope                        |

## Commands and plan construction

```rill
let message = "hello world"
let paths = [path "a.txt", path "b c.txt"]

^printf "%s\n" $message
^printf "<%s>\n" ...$paths

let sorted = plan { ^printf "%s\n" pear apple | ^sort }
run sorted
```

A command statement beginning with `^` runs one external pipeline and returns Unit
on success. To use a pipeline in an expression, wrap it in `plan { ... }` and pass
the plan to a function such as `capture` or `stream`. `|` connects external stages.
`|>` passes a value to a function, as in `stream sorted |> lines`. The spread passes two
paths to `printf`, which prints `<a.txt>` and `<b c.txt>` on separate lines.

Newlines may surround `|` within a buffered pipeline. At the interactive prompt,
leave `|` at the end of a line to request the next stage before submitting the entry.

The first word after `^` supplies the executable. It can be a literal or a scalar
substitution and must be nonempty. The remaining words supply arguments.

| Command word                     | Contribution to the argument vector                                                                   |
| -------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `file*.txt`                      | One literal argument. Wildcards, `~`, parentheses and brackets are ordinary characters here.          |
| `"two words"`                    | One argument using the language's string escapes. Quoted words preserve spaces and never interpolate. |
| `$name` or `$(expression)`       | One String, Path or Bytes value, including an empty value. NUL raises an error.                       |
| `...$name` or `...$(expression)` | One argument per List element, using the same scalar rules. An empty List contributes no arguments.   |

Space, tab and carriage return separate words. A newline ends a complete command.
Quote operators and delimiters to pass them literally. Other Unicode whitespace inside
a word is data. Rill has no word splitting, backtick evaluation or backslash line
continuation. Adjacent quoted, unquoted and substituted fragments are invalid. Use
`$(prefix + suffix)` to build a single String argument.

Arguments and redirect paths evaluate left to right across the pipeline. An embedded
expression can have effects during construction. The described commands start and
redirection files open only when the plan is launched.

Argument diagnostics use zero-based stage and `argv` indices, with the executable at
index zero. Redirections do not occupy argument indices; each expanded List element
does. Invalid redirection paths are reported separately from argument failures.

`command executable arguments` builds a one-stage plan from an executable and a List.
`pipe left right` joins two plans and keeps each stage's settings. The following
functions return a new plan.

| Operation                        | Effect                                                                                        |
| -------------------------------- | --------------------------------------------------------------------------------------------- |
| `with_cwd path pipeline`         | Resolve an absolute directory name now and use it for every stage at launch.                  |
| `with_env record pipeline`       | Overlay names and values on each stage's environment using the validation rules of `set_env`. |
| `without_env names pipeline`     | Remove the listed names from every stage. A later `with_env` can restore them.                |
| `with_stdin path pipeline`       | Read the first stage's stdin from the file.                                                   |
| `with_stdout` or `append_stdout` | Take a path and a plan. Truncate or append to the last stage's stdout file.                   |
| `with_stderr` or `append_stderr` | Take a path and a plan. Truncate or append to the last stage's stderr file.                   |
| `stderr_to_stdout pipeline`      | Duplicate the last stage's current stdout onto stderr.                                        |

Apply an override before `pipe` to target just that component. At launch, each stage
inherits the session cwd and environment with its own overrides applied. The stage's
cwd determines relative redirect paths and its PATH determines executable lookup.
`with_cwd` saves the directory's physical pathname. If that name no longer resolves
to a directory at launch, the launch fails.

## Redirection

`<`, `>`, `>>`, `2>` and `2>>` take a single path word. `>` and `2>` truncate the
file, while `>>` and `2>>` append. New files use ordinary permissions subject to the
process umask. `2>&1` duplicates stdout onto stderr and takes no path. Other descriptor
redirects and here-documents are unsupported.

Each stage starts with its pipeline endpoints, then applies redirections from left to
right. In a non-final stage, `2>&1 > file` leaves stderr on the pipe and sends stdout
to the file. With `> file 2>&1`, both streams go to the file. If opening a file fails,
the shell aborts the launch and cleans up the job. An earlier redirect may already have
created or truncated a file.

## Execution functions

| Call               | Result                                                                                         |
| ------------------ | ---------------------------------------------------------------------------------------------- |
| `execute pipeline` | Run in the foreground with inherited standard streams. Return the JobReport.                   |
| `run pipeline`     | Run as for `execute`, check every stage's policy and return Unit.                              |
| `capture pipeline` | Collect stdout and stderr concurrently. Return both as Bytes alongside the report.             |
| `stream pipeline`  | Yield stdout as a stream of Bytes and check completion when the stream ends.                   |
| `start pipeline`   | Start an external job in the background and return its Job handle.                             |
| `wait handle`      | Return a background job's report. Waiting on a stopped process job raises JobStopped.          |
| `check report`     | Raise ProcessError for cancellation or a failed stage. Otherwise return Unit.                  |
| `fg handle`        | Foreground a process job and check it, or resume a suspended evaluation and return its result. |
| `bg handle`        | Resume a stopped external job in the background and return Unit.                               |
| `cancel handle`    | Cancel the job, await cleanup and return Unit.                                                 |
| `jobs ()`          | Return a List of snapshots of session jobs.                                                    |

`start`, `stream` and `through` finish the launch handshake before returning. A helper
that cannot set up a stage or execute its program reports a launch error. A program
that starts successfully can still fail later, even after it has produced output.

`capture` returns `{stdout, stderr, report}` and preserves trailing newlines and NUL.
A nonzero exit appears in the report. The default combined stdout and stderr limit is
64 MiB. Set `max_bytes` with `process.capture_with` to change it. Exceeding the limit
cancels and reaps the job and raises LimitExceeded with the observed count.

By default `run` and `execute` inherit stdin. `capture`, `stream` and `start` read
from `/dev/null`. `start` inherits stdout and stderr, so a background program can
write while the user edits. Explicit redirections override these defaults.

For interactive `capture`, `stream` and `through`, the shell stays in the foreground
and coordinates signals for the job. With `stream` and `through`, inherited stderr
that points to a terminal is relayed by the supervisor. This lets those jobs write
with TOSTOP enabled. Use `run` or `execute` for a program that needs foreground
terminal access.

`through pipeline byte_stream` feeds the input stream to the first stage and yields
Bytes from the last stage's stdout. It pumps input and output concurrently, inherits
stderr and checks completion. Redirecting the first stage's stdin or the last stage's
stdout would sever one of these connections and raises an error. Cutoff and failure
propagate to the input stream.

```rill
files (path ".")
  |> map { e => {name: display_path e.name, size: e.size} }
  |> collect
  |> to_json
  |> chunks
  |> through plan { ^cat }
  |> write_stdout
```

Here `to_json` encodes the entire List as one document. To read a process that emits
one JSON document per line, use `stream` followed by `lines` and `map from_json`.

## Job states and completion

`jobs ()` lists process jobs as `running`, `stopped` or `completed`. A suspended Rill
evaluation appears as a stopped job of kind `evaluation`. When an external job
finishes, its JobReport contains the following fields.

| Field        | Meaning                                                                                                                     |
| ------------ | --------------------------------------------------------------------------------------------------------------------------- |
| `id`         | Job ID assigned by the session.                                                                                             |
| `stages`     | List in pipeline order. Each Record has `index` (zero-based), `termination`, `accepted_codes` and `expected_cutoff` (Bool). |
| `completion` | `Completion.Finished`, `Completion.Cutoff {reason}` or `Completion.Cancelled {reason}`. The reason is a diagnostic String.  |
| `failure`    | `Option.Some` containing the rightmost unacceptable stage index, or `Option.None`.                                          |

`termination` is `Termination.Exited {code}` or `Termination.Signaled {signal}`.
By default each stage accepts exit code zero. `accept_exit codes pipeline` replaces
the last stage's policy with a nonempty List of codes in 0–255. Reports list them in
ascending order with duplicates removed. A real exit status of 127 appears in the
report. Failure to execute raises a launch error.

The shell checks from the last stage toward the first. SIGPIPE is expected when the
stage still writes to a connected downstream pipe and no downstream stage has failed.
Either stdout or stderr can remain connected after redirection. During an intentional
consumer cutoff, the supervisor can also recognize a termination signal it recorded
for cleanup. The report retains the actual signal. A CPU-bound upstream process can
keep running after its downstream process exits.

`check` raises ProcessError when `failure` is present or `completion` is Cancelled,
even if a cancelled job's children all exited zero. A stream that produced bytes can
still fail its final status check. A `take` cutoff preserves errors already observed.
Ctrl-C cancels the evaluation, waits for owned cleanup and skips the remaining
expressions in that entry. `attempt` cannot intercept it. Interrupting `wait` leaves
the independently started background job available to a later entry.

### Suspension and job control

An interactive stop preserves the evaluation and its open resources. Before returning
to the prompt the session freezes its owned process groups and observes them stop or
exit. Other entries can then run. `fg` resumes the saved groups and evaluation. Its
lexical captures refer to the original bindings. A resumed `pwd ()` or a new launch
sees the current session directory and environment.

`fg` delivers the resumed value to its caller without displaying it separately. A
resumed declaration publishes on success. New names are visible in the next entry,
while the `fg` caller keeps its original lexical environment. A nominal-name conflict
at publication raises an error. Earlier effects remain visible.

`bg` requires an external process job. `wait` cannot drive a suspended language
continuation. When a stage stops during a process wait, the shell stops the rest of
the pipeline before reporting the stop. This also applies to waits inside `merge`.
A purely in-process evaluation can be stopped and resumed through its
handle even though it has no process group. A completed external job can be checked
with `fg` without a terminal handoff. An evaluation cannot `fg`, `wait` or `cancel`
itself or its attached jobs. Separately started jobs remain controllable. In a script,
a stopped process source raises ProcessError and is cleaned up.

## Stream ownership and scopes

A stream token grants one consumer the right to pull items. Aliases share the same
token. A transform consumes it and returns a new stream. A sink consumes it outright.
Using a consumed alias raises StreamConsumed. `close stream` closes the source without
pulling more items and returns Unit once cleanup succeeds.

```rill
do {
  let input = files (path ".")
  let alias = input
  let output = input |> take 5
  collect alias # StreamConsumed: ownership moved into output
}
```

Each top-level statement has its own resource scope. Ordinary functions share that scope
and can return streams for the caller to consume in the same statement. Use a `do`
block to bind a stream locally and drain it before leaving the block. If a handle
escapes through a top-level binding, a closure or a container, the statement raises
ResourceEscape. This also applies to consumed handles. Receiving an item in a callback
confers no right to drain the upstream stream again.

If the final expression of an interactive entry returns a stream, the shell drains
it for display before publishing the entry's bindings. Returning a stream directly
from a script statement raises UnconsumedStream. An unused local stream is closed
at the statement boundary without pulling items for their effects. Scope exit closes
remaining resources on success, error and cancellation. A source may already have
launched a process, so closing it can require cancellation and reaping. A background
job created by `start` belongs to the session and its Job handle can escape.

## Consumption and materialization

All stages in an external pipeline start before the shell waits for completion. A slow
reader applies backpressure through the pipe. Its capacity is a property of the OS.
Rill reads process output in blocks and may split a larger Bytes value when writing to
`through`. Programs must accept arbitrary chunk boundaries.

`lines` buffers bytes across chunks until LF or EOF, then decodes the record as strict
UTF-8. At LF it removes the delimiter and one preceding CR. At EOF it emits any
remaining bytes as a final line, including a final CR. Empty input yields no lines.
A trailing LF ends the last line without adding an extra one. Invalid UTF-8 raises
DecodeError. The default limit is 8 MiB per line, counting a CR before LF and excluding
LF itself. Set `max_line_bytes` with `text.lines_with` to change it.

`map`, `filter` and `filter_map` process Lists eagerly and Streams on demand. Each
callback runs once per visited item in input order. Consuming `take 0` closes its
source without requesting an item. `sort_by` materializes its input and evaluates the
sort key once per item before a stable sort.

`collect` stores stream items in a List. For a stream of Bytes, `collect` keeps the
chunk boundaries and `collect_bytes` joins the chunks into a single Bytes value.
Collecting stream handles in a List does not extend their lifetime. By default, `collect`
accepts up to 1,000,000 items and 64 MiB of retained data. Shared backing objects
count once, including list storage, captured environments and reachable code. The
estimate uses known capacities and owned payloads. It excludes allocator overhead,
collection bucket layouts and the session's OS resources behind Job handles. See
[limit options](#explicit-limit-options) to configure individual operations.

## Resource-owning producers

`seq.produce {acquire, step, release}` validates three callbacks and creates a stream.

| Callback               | When called                                 | Result                                               |
| ---------------------- | ------------------------------------------- | ---------------------------------------------------- |
| `acquire ()`           | On first demand                             | Initial state                                        |
| `step state`           | Once per requested item, until exhaustion   | `Option.Some {value: [item, next]}` or `Option.None` |
| `release state reason` | During cleanup after successful acquisition | Unit                                                 |

Each producer has a child resource scope. Acquisition and step callbacks can keep
resources there across calls. A producer callback cannot consume or adopt a stream
owned by an outer scope. Closing before first demand skips both `acquire` and
`release`. If acquisition fails, Rill closes the child scope. Once acquisition succeeds,
Rill calls `release` exactly once during normal cleanup, then closes any remaining
child resources. Release receives the latest successful state. A failing or exhausted
step leaves the previous state available for release.

The `seq.CloseReason` cases are `Exhausted`, `Closed`, `Cutoff`, `Failed {error}` and
`Cancelled`. Leaving the scope uses `Closed`. Stopping a job for later resumption keeps
the producer open. Once cleanup begins, its reason is fixed.

For example, this producer counts from zero. `take 2` causes `release` to receive
state `2` and reason `seq.CloseReason.Cutoff`. The callback prints `stopped at 2`.

```rill
seq.produce {
  acquire: { () => 0 },
  step: { n => some [n, n + 1] },
  release: { n reason => match reason of {
    seq.CloseReason.Cutoff => print ("stopped at " + string n),
    _ => ()
  } }
} |> take 2 |> collect
```

Cleanup attempts every release. If the operation already failed, its error keeps
its source location and cleanup failures appear as notes. Otherwise the first
cleanup failure becomes the primary error. Cancellation also retains cleanup diagnostics.
A release callback can use `attempt` to handle its own errors. Further interrupts wait
while cleanup runs, and GC never calls `release`. A release callback that loops forever
can therefore prevent graceful shutdown.

## Multi-input streams

`zip inputs` and `merge inputs` take a List of Streams from the current scope. Both
check every token and reject duplicate streams before taking ownership of any input.
An empty List gives an empty stream. Failure or downstream cutoff closes all inputs.

`zip` pulls from left to right and emits one List per complete tuple. It stops when the
shortest input ends. If an earlier input already yielded an item for that tuple, the
item is discarded. The next tuple starts only on demand.

`merge` preserves each input's order and finishes when every input ends. Across inputs,
order depends on readiness. The scheduler polls round-robin and can service another
input while one waits for I/O. Each input has at most one pending item, whose payload
can itself be large. Language callbacks take turns at VM checkpoints.

The first observed failure takes precedence. Inputs polled together are checked in
the supplied polling order. Cleanup continues after a failure and records secondary
errors as notes. A process source must finish its job checks even after its output
pipe reaches EOF.

## Core library contracts

### Sequence operations

In the table, `sequence` accepts either a List or a Stream. Mapping, filtering,
taking and dropping preserve that input category. A Stream can be consumed only once.

| Call                                 | Result                                                                                                    |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------- |
| `map f sequence`                     | One result of `f` per item, in order.                                                                     |
| `filter p sequence`                  | The items for which `p` returns true. The predicate must return Bool.                                     |
| `filter_map f sequence`              | Emit the payload of each `Option.Some` and skip each `Option.None`.                                       |
| `take n sequence`, `drop n sequence` | Keep or skip the first `n` items. `n` must be a nonnegative Int.                                          |
| `fold f initial sequence`            | Apply `f accumulator item` in order and return the final accumulator.                                     |
| `each f sequence`                    | Call `f` for each item, discard callback results and return Unit.                                         |
| `find p sequence`                    | Return the first match as an Option.                                                                      |
| `any p sequence`, `all p sequence`   | Stop as soon as the Bool result is known. On empty input, return false and true respectively.             |
| `sum sequence`                       | Add items of one numeric kind with checked arithmetic. Empty input yields Int zero.                       |
| `sort_by key sequence`               | Return a stably sorted List. Keys must all be Ints, all Floats or all Strings.                            |
| `range start end`                    | Yield ascending Ints from `start` up to, but excluding, `end`. A reversed or empty range yields no items. |

`flat_map transform sequence` processes one inner sequence at a time. For List input
each callback must return a List. For Stream input it can return either a List or a
Stream. Each inner sequence finishes before the next callback runs. Cutoff, failure
or cancellation closes the current inner and outer streams.

`group_by`, `count_by` and `unique_by` take a function that returns a String key.
A Stream is collected before key evaluation begins. The function runs once per item
in order. `group_by` and `count_by` return Records in first-key order. Each group
preserves item order. `unique_by` returns a List with the first item for each key.

`fold_until step initial sequence` requires `step acc item` to return
`Control.Continue {value}` or `Control.Stop {value}`. Stop closes the remaining input
and waits for producer cleanup before returning the payload. An error already observed
still takes precedence. Empty input returns the initial value. `find`, `any` and `all`
use this operation to short-circuit.

`unfold step initial` calls `step state` on demand. `Option.Some {value: [item, next]}`
yields one item and sets the next state. `Option.None` ends the stream. Consuming a
`take 0` view never invokes `step`. Use `items` to traverse an existing List lazily and
`chunks` to yield a Bytes value as one stream item. Empty Bytes yields no items.

### Byte streams and file data

`split_nul` and `text.split_nul_with {max_record_bytes}` split Bytes chunks on NUL into Bytes
records without UTF-8 decoding or CR stripping. Delimiters are excluded, adjacent
delimiters yield empty records, and a final unterminated nonempty record is emitted.
A trailing delimiter adds no extra record. Default record size is 8 MiB; overflow fails
rather than publishing a truncated record. Chunk boundaries do not change records.

`read_file path` opens a regular file and returns a scoped byte stream. `read_bytes`
collects its contents into one Bytes value. `read_text` reads and decodes strict UTF-8.
Both default to 64 MiB. A known filename can be read through a directory that grants
search permission alone.

`write_file path stream` opens and truncates a regular file before requesting the first
chunk. `append_file` opens it for appending. Each consumes Bytes and closes the file
before returning. A later error can leave a partial file. In particular, a truncating
sink that names its own input can erase the data before reading begins. File operations
resolve paths against the session directory at open time. Open descriptors survive a
later `cd`. Use process plans for devices and FIFOs.

`write_stdout` and `write_stderr` drain a byte stream to the named destination and
finalize its producers. `print` writes a String and LF to stdout. `eprint` does the
same on stderr. `write_text` and `write_bytes` write to stdout without adding a newline.

`stdin ()` borrows descriptor 0 and never closes it or changes its status flags. At most
one live stdin source exists per session, including suspended evaluations. EOF, close,
cutoff, errors, and scope exit release its lease. Reading may buffer a chunk; closing
discards any already-read unconsumed bytes. A command inheriting stdin is rejected while
the lease exists; explicit input redirection, `through`, and sources whose stdin is
`/dev/null` remain usable. With `-c` or a source file, stdin is data; when the script
itself comes from stdin, source loading consumes it before evaluation.

```rill
stdin ()
  |> lines
  |> map { line => parse_int (trim line) }
  |> sum
  |> string
  |> print
```

### Paths and directory entries

Filesystem path parameters accept Path, String, or Bytes without NUL; operations return
Path where a path is produced. `join_path base child` inserts one separator when needed;
an absolute child replaces the base and an empty child preserves it. It does not
normalize `..`, resolve symlinks, or consult cwd. `basename` and `dirname` ignore
trailing separators. Both return `.` for empty input and `/` for a path containing
only separators. For example, `dirname "a/b"` returns the Path `a`, and
`dirname "b"` returns the Path `.`.

`files directory` opens the directory when called. Each item is a Record with four
fields. `name` is the basename as a Path. `path` joins the supplied directory to that
name. `kind` is `"file"`, `"directory"`, `"symlink"` or `"other"`. `size` is the Int
byte size reported by the entry's metadata. Metadata describes a symlink itself.
Lookups use the open directory even if the session later changes cwd. Hidden entries
are included, `.` and `..` are skipped, and iteration order is unspecified. An error
reading an entry or its metadata fails the stream.

`glob pattern` accepts a String or Bytes pattern and returns a List of Paths sorted
by native bytes. POSIX `*`, `?` and bracket expressions are supported. A leading dot
must match explicitly. There is no brace or tilde expansion, and `**` has no recursive
meaning. No matches yields an empty List. A traversal error fails the operation. The
64 MiB result limit includes the paths and the space used to store their records.

### JSON documents

`from_json` accepts one UTF-8 JSON document as Bytes or String. Duplicate object names,
comments and trailing commas are errors. An integer token must fit in Int. A token
with a fraction or exponent becomes a finite Float. Rill reports overflow even if an
approximate representation would fit in another numeric kind.

`to_json` encodes Null, Bool, Int, Float, String, List and anonymous Record. An
unsupported value produces an error identifying its path in the document. A Float with
an integral value keeps a fraction or exponent so it decodes as a Float again. Input
and output default to 64 MiB per document. Both directions count the root as depth 1
and allow a maximum depth of 256 by default.

### Explicit limit options

Options are anonymous Records. Missing keys use the built-in defaults. Unknown keys,
negative limits and non-Int limits raise errors. Zero is a real limit. For example,
`max_line_bytes: 0` permits an empty line but rejects one containing a byte.
`max_depth` must be at least one.

| Operation                                                           | Option keys              |
| ------------------------------------------------------------------- | ------------------------ |
| `process.capture_with options pipeline`                             | `max_bytes`              |
| `seq.collect_with options stream`                                   | `max_items`, `max_bytes` |
| `seq.collect_bytes_with options stream`                             | `max_bytes`              |
| `text.lines_with options byte_stream`                               | `max_line_bytes`         |
| `text.split_nul_with options byte_stream`                           | `max_record_bytes`       |
| `fs.read_text_with options path`, `fs.read_bytes_with options path` | `max_bytes`              |
| `json.from_json_with options input`                                 | `max_bytes`, `max_depth` |
| `json.to_json_with options value`                                   | `max_bytes`, `max_depth` |
| `seq.sort_by_with options key sequence`                             | `max_items`, `max_bytes` |

The unqualified forms use the default limits. `collect_bytes` defaults to 64 MiB.
Sorting uses the collection limits for both List and Stream input. Its byte budget
includes the input and cached keys together, counting shared objects once. Exceeding a limit raises an error. Earlier effects, such as bytes
already written by a callback, remain visible.

## Session state and shutdown

`pwd ()` returns a Path. `cd path`, `set_env name value` and `unset_env name` affect
later reads and launches, including when called inside a stream callback. Background
jobs retain the environment and directory they received at launch. `get_env name`
returns an Option of Bytes. Names must be nonempty Strings without NUL or `=`. Values
passed to `set_env` can be String or Bytes and must be NUL-free.

`jobs ()` returns Records containing `id`, `handle`, `kind` and `state`. The session
assigns stable job IDs and retains completed process reports. A script that discards
the Job handle returned by `start` can recover it from this list. Listing a job does
not acknowledge completion. Before script EOF, use `wait`, `fg` or `cancel` for each
background job, even if its children have already exited. An unacknowledged job at
EOF triggers an error and cleanup.

`exit code` refuses to exit while a job is live or stopped. Ctrl-D at an empty prompt
requests `exit 0`. `exit_force code` cancels session jobs and restores the terminal
before exiting. Dropping a handle cannot detach its job.

Cancellation closes the relevant channels and sends SIGTERM to owned live groups.
Stopped groups also receive SIGCONT. After one second, the supervisor escalates to
SIGKILL if needed, then waits for the owned children to be reaped. The grace period
determines when escalation begins. Cleanup can take longer. Cutoff follows the same
policy when closing a channel is insufficient. Descendants can leave a process group.
Signal authority ends when the shell releases the group, even if it retains a report.

### Script exit status

| Outcome                                     | Status                                        |
| ------------------------------------------- | --------------------------------------------- |
| Normal completion                           | 0                                             |
| `exit code`                                 | Requested code in 0–255                       |
| Unhandled language or I/O error             | The error's `exit_status`, or 1 if absent     |
| Invalid invocation or invalid script syntax | 2                                             |
| User interrupt                              | 130                                           |
| Checked stage rejected its exit code        | That code, or 1 if the rejected code was zero |
| Checked stage terminated by signal          | `128 + signal`, capped at 255                 |

Operation limits apply to the operation's own data. Exhausting the process allocator
can abort the shell before destructors or release callbacks run.
