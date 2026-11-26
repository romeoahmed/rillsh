# Interaction

Use this guide to choose an input mode, edit a command and understand what the shell
displays. Terminal capabilities and storage locations are described in [Platform](platform.md).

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

In the rich editor, Alt-Enter or Ctrl-J always inserts a newline. Newlines preserve
the text and indentation the user entered. A syntax error restores the submitted
buffer for editing. A runtime error leaves earlier effects in place and returns to a
fresh prompt. Each submission is one history item, subject to the [history rules](#history-and-recovery).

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
| Move to logical line boundaries               | Home/End; Ctrl-A/Ctrl-E aliases                  |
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
interrupt/stop behavior follows [execution](execution.md). Ctrl-Z retains its Unix
suspend meaning; undo has a separate binding.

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

Oversized submissions do not execute a prefix and do not enter persistent history.
Reedline may retain its latest leading-space exclusion for in-memory recall even when
submission is rejected; this is part of the native editor buffer policy. Plain input
bounds its accumulated source while reading; rich input is checked after submission.
There is no time-based inference that rapidly typed characters are pasted text.

## Completion, highlighting, and responsiveness

Highlighting uses lexer spans without filesystem access or evaluation. Completion uses
published names, value kinds, remaining function parameters and the first documentation
line, escaped and bounded for display. Local names come from AST scope and binding
patterns, including command substitutions and unfinished buffers whose delimiters can
be completed. Later declarations outside a recursive group are not visible. Local bindings hide global signatures and
field metadata. Initializers are never run, so unpublished local values have no field
suggestions. Field completion inspects materialized Records and nominal payloads;
it never calls a function.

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

While editing, the coordinator handles signals, child state, deadlines and owned I/O.
Reedline owns repaint scheduling. Plain color mode skips highlighting; large input may
also lose highlighting, but submission always uses the complete parser result.

## Text, styles, and output

The editor uses one palette for strings, scalar literals, keywords and pipeline syntax,
with plain text for other tokens. Native hints and diagnostics provide their own styles.
Color has no semantic role and never replaces useful wording; there is no markup parser
or theme language. [Platform](platform.md#terminal-profile-and-color) defines capability
detection and color precedence.

Diagnostics, completion labels and automatic value summaries escape control and
bidirectional-formatting characters. Reedline renders the editable buffer, native
history navigation and hints. Explicit text and byte writes preserve the supplied data.

Diagnostics carry an error kind, message, optional source range and cleanup notes. The
CLI renders them; evaluators and codecs never print into a pipeline. Completion
signatures describe remaining parameters, not a static type or effect system. The
language and execution references own accepted arguments and materialization rules.

Messages use concise English and public type/function names, with an actionable
correction when known. Structural previews show up to eight elements or fields, four
levels of nesting, and sixteen bytes; ellipses mark abbreviation.

A Record displays up to 100 field/value rows. A nonempty List displays up to 100
items. For a List of Records, the first item supplies up to eight column names. All
displayed items must be Records with the same field count and those named columns.
Otherwise the table shows indices and values. Tables use up to 240 terminal cells
and indicate omitted rows or fields with an ellipsis or a count.

A returned Stream displays each non-Unit item as it arrives and finishes cleanup before
publication. Functions display their remaining parameters, and a JobPlan displays a
description. Use `write_bytes`, `write_text` or `to_json` when output must have a
specific representation.

Shell-owned job notifications and relayed output use a coordinated clear/write/redraw
operation that preserves the edit buffer, cursor, and viewport. Direct inherited output
from background programs may still interleave; the shell cannot safely interpret
arbitrary program escape sequences. Ctrl-L restores its own editing area.

## History and recovery

The rich editor keeps up to 10,000 entries in Reedline's file-backed history. A
nonempty submission is eligible even when evaluation fails. Consecutive identical
entries are stored once. An entry beginning with an ASCII space is available only
in memory, and only the latest such entry is kept for recall. Plain input uses no
history backend.

The backend encodes newlines with the marker `<\n>` and reads line endings as LF or
CRLF. Entries containing that literal marker or ending in a carriage return are
omitted from history with a notice, because reloading would change their source.
Oversized submissions are also omitted. Existing files must use the
backend's native format; Rill maintains no custom history codec or compatibility reader.

Use the private XDG state location and permissions specified in [platform](platform.md).
Unavailable storage reports a notice and keeps in-memory editing usable.

Before handing the terminal back or suspending, the session restores its saved
attributes. It checks foreground ownership before resuming raw input after suspension.
