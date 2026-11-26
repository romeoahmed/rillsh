# Interaction

Rill reads a script as one entry. At a terminal, it prompts for entries and displays
their results. See [Platform](platform.md) for terminal requirements and file locations.

## Invocation and session boundaries

| Invocation                     | Input and output                                                                               |
| ------------------------------ | ---------------------------------------------------------------------------------------------- |
| `rillsh` with terminal stdin   | Read interactive entries from the controlling terminal.                                        |
| `rillsh` with redirected stdin | Read stdin as one script before evaluation.                                                    |
| `rillsh -c SOURCE`             | Evaluate one source argument. Stdin is available to the program.                               |
| `rillsh FILE [ARG ...]`        | Read the script from FILE. `args ()` returns its arguments as a List of Bytes.                 |
| `rillsh -i`                    | Request an interactive session even with redirected stdin. A controlling terminal is required. |

`--` ends option parsing. `-i`, `-c` and FILE are alternative input modes. Only FILE
accepts positional arguments. Other modes return an empty List from `args ()`.
Scripts read from a file or stdin are limited to 16 MiB of UTF-8 source.

Interactive startup reads the user's [XDG configuration file](platform.md#xdg-storage).
`--config FILE` selects a different file and `--no-config` skips it. The two options
conflict. `--config` also conflicts with FILE and `-c`. A missing default file is
silently skipped. An error reading an explicitly selected file or evaluating startup
code produces a diagnostic and leaves the prompt available.

The REPL parses the entire entry before running it. Its automatic display writes the
final value to stderr. Unit and declarations have no display. Explicit output, such as
`print`, still goes to its specified destination. Noninteractive execution skips the
prompt, startup configuration, history and automatic display.

## Expression submission

Enter submits the buffer when the parser accepts it or finds invalid input. If the
parser needs more input, Enter inserts a newline, regardless of cursor position. For
example, an unclosed closure needs another line, but a bare function name or partial
application is a complete expression. The editor never calls a function to decide
whether the entry is complete.

In the rich editor, Alt-Enter or Ctrl-J inserts a newline without submitting. After
a syntax error, the editor restores the buffer for correction. A runtime error
returns to a fresh prompt and leaves earlier effects in place. A multiline entry
counts as one submission for [history](#history-and-recovery).

`--check` parses and structurally validates a file, `-c` source or stdin. Type errors
that depend on evaluation can still occur when the program runs. `--format` prints
source with two-space structural indentation, trims exterior horizontal whitespace and
preserves comments, tokens and multiline literal contents. Both modes skip evaluation
and import loading. They reject invalid source and script arguments. Formatting writes
to stdout, leaving the source file intact.

## Familiar terminal controls

The rich editor uses Reedline's Emacs bindings with the following Rill shortcuts.
Copy and paste are handled by the terminal emulator.

| Action                                        | Default input                                    |
| --------------------------------------------- | ------------------------------------------------ |
| Move one grapheme; delete before/after cursor | Left/Right; Backspace/Delete                     |
| Move within multiline input                   | Up/Down; at the first/last row, navigate history |
| Move to line start                            | Home or Ctrl-A                                   |
| Accept a history hint or move to line end     | End or Ctrl-E                                    |
| Insert newline without submission             | Alt-Enter or Ctrl-J                              |
| Submit according to parser state              | Enter at any cursor position                     |
| Edit the buffer in an external editor         | Ctrl-O                                           |
| Complete; navigate candidates                 | Tab; Tab/Shift-Tab in the menu                   |
| Search previous input incrementally           | Ctrl-R                                           |
| Undo; redo                                    | Ctrl-_; Alt-r                                    |
| Delete preceding word                         | Ctrl-W                                           |
| Delete to logical line end                    | Ctrl-K                                           |
| Close completion or history search            | Escape                                           |
| Cancel current entry                          | Ctrl-C                                           |
| Request EOF on empty buffer; delete otherwise | Ctrl-D                                           |
| Suspend the shell while editing               | Ctrl-Z                                           |
| Redraw; show help                             | Ctrl-L; F1                                       |

Word deletion follows Reedline’s native word boundaries; it does not tokenize Rill. A
completion menu consumes Enter to accept a candidate, never to execute it. Escape closes
an overlay without clearing the main buffer. History search explicitly indicates when
no entry matches. Accepting a match returns to editing without executing it.

Ctrl-C discards the unsubmitted entry. Ctrl-D requests `exit 0` only when the buffer is
empty; outstanding jobs follow the execution shutdown contract. Ctrl-Z restores terminal
state and suspends the shell, retaining the buffer for resume. During evaluation,
interrupt/stop behavior follows [execution](execution.md).

## Prompt and external editing

The rich prompt shows the session's PWD followed by `rill>`. A nonzero exit status
and a count of stopped jobs appear when applicable. The shell takes the first 160
Unicode scalars of the displayed PWD and escapes control characters. Ctrl-C records
status 130. The next successful entry clears the status marker.

Ctrl-O writes the buffer to a `.rill` file in a private temporary directory. The shell
runs the executable named by VISUAL, falling back to EDITOR and then `vi` when a
variable is unset. Use an executable wrapper if the editor needs extra arguments.
The editor receives the temporary filename and owns the terminal while it runs.
On a successful exit, Rill reopens the temporary pathname so editors that save by
atomic replacement work too. The saved file must be regular, valid UTF-8 and at
most 1 MiB. Its text replaces the buffer for further editing. An error leaves the
original buffer available. Stopping the external editor suspends this editing session
until the shell resumes it.

## Paste and input limits

A bracketed paste inserts its contents into the rich editor as one edit. An embedded
newline remains in the buffer until submission. Characters that normally invoke
shortcuts are inserted literally. At this input boundary CRLF and lone CR become LF.
Files, arguments and process output retain their original bytes. Reedline and Crossterm
handle paste buffering, decoding, undo and key sequences. A large paste can consume
memory before the submission limit applies.

| Resource                        | Policy                                                                    |
| ------------------------------- | ------------------------------------------------------------------------- |
| Submitted source                | Reject entries exceeding 1 MiB before parsing or execution                |
| Editable buffer, paste and undo | Reedline's native behavior; no Rill memory ceiling                        |
| History                         | At most 10,000 entries; no aggregate byte ceiling                         |
| Completion results              | At most 200 candidates; 1 MiB total insertion, label and description text |

Oversized entries are never executed or saved to disk. Plain input enforces the
limit as it reads. The rich editor checks the submitted buffer and may still recall
a leading-space entry in memory.

## Completion, highlighting, and responsiveness

Highlighting uses lexer spans without filesystem access or evaluation. Completion uses
published names, value kinds, remaining function parameters and the first documentation
line, escaped and bounded for display. Local names come from AST scope and binding
patterns, including command substitutions and unfinished buffers whose delimiters can
be completed. Later declarations are visible only within a recursive group. A local
binding hides a global of the same name, including its signature and fields. Field
completion reads stored Records and nominal payloads without running initializers.

Tab requests filename completion where a path is expected. The shell gives its
filesystem helper a 200 ms deadline and cancels superseded requests. At most one
helper is active or awaiting reaping. A reply applies only to the buffer and cursor
position that requested it. It is discarded when either changes.

The editor accepts a single candidate immediately. At the end of the buffer it appends
a space after a completed file. A quoted directory at the end stays open so the next
component is part of the same argument. The candidate list includes dangling symlinks
and follows links to directories for continuation. The displayed label escapes path
bytes for the reader. The inserted text uses Rill quoting, or a Bytes or Path expression
for non-UTF-8 names, so even spaces, quotes and dollar signs survive as filename data.

Highlighting may be disabled for large buffers. The parser still checks the entire
entry on submission.

## Text, styles, and output

When color is enabled, the editor highlights strings, scalar literals, keywords and
pipeline syntax. See [Platform](platform.md#terminal-profile-and-color) for color selection.

Diagnostics include an error kind and message, with a source range and cleanup notes
when available. Diagnostics, completion labels and automatic summaries escape control
and bidirectional formatting characters. Explicit text and byte writes preserve them.

Nested values and streamed items use short previews. A preview shows up to eight
elements or fields, four levels of nesting and sixteen bytes of a Bytes value.

A Record displays up to 100 field/value rows. A nonempty List displays up to 100
items. For a List of Records, the first item supplies up to eight column names. All
displayed items must be Records with the same field count and those named columns.
Otherwise the table shows indices and values. Tables use up to 240 terminal cells
and indicate omitted rows or fields with an ellipsis or a count.

If the last expression returns a Stream, the REPL displays each non-Unit item as
it arrives and finishes cleanup before publishing bindings. Functions display their
remaining parameters. A JobPlan appears as `<JobPlan>`. Use `write_bytes` or
`write_text` for exact output, and `value |> to_json |> write_bytes` to write a JSON document.

Job notifications preserve the edit buffer and cursor. Background programs that write
directly to the terminal can disrupt the display. Press Ctrl-L to redraw the prompt.

## History and recovery

The rich editor keeps up to 10,000 entries in Reedline's file-backed history. A
nonempty submission is eligible even when evaluation fails. Consecutive identical
entries are stored once. An entry beginning with an ASCII space is available only
in memory, and only the latest such entry is kept for recall. Plain input uses no
history backend.

The backend encodes newlines with the marker `<\n>` and reads line endings as LF or
CRLF. Entries containing that literal marker or ending in a carriage return are
omitted from history with a notice, because reloading would change their source.
Existing files must use Reedline's history format.

Use the private XDG state location and permissions specified in [platform](platform.md).
Unavailable storage reports a notice and keeps in-memory editing usable.

Before handing the terminal back or suspending, the session restores its saved
attributes. It checks foreground ownership before resuming raw input after suspension.
