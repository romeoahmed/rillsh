# Platform

Rill supports Linux with glibc and macOS. Both use the same language, executable
lookup rules and user-directory layout. This reference covers the points where a
Rill program or an interactive user encounters the host operating system.

## Standards and support boundary

The system interface uses POSIX.1-2024 terminology. Support depends on the specific
facilities Rill uses. Platform differences are isolated in `rill-system`.

| Area                          | Baseline                                 | Project boundary                                             |
| ----------------------------- | ---------------------------------------- | ------------------------------------------------------------ |
| Implementation language       | Current stable Rust, Edition 2024        | Cargo workspace; C is confined to Tree-sitter                |
| Processes and system services | POSIX.1-2024 / Issue 8                   | Linux/macOS user-space APIs; no POSIX shell grammar claim    |
| User directories              | XDG Base Directory 0.8                   | Same config/state policy on both platforms                   |
| Text and segmentation         | UTF-8 and supported library Unicode data | Extended grapheme editing; byte-preserving native paths      |
| JSON                          | RFC 8259                                 | Stricter duplicate-key and numeric-range policy in execution |
| Terminal UI                   | Modern VT/xterm-compatible UTF-8 profile | SGR, cursor control, bracketed paste; plain fallback         |

`termios` controls a terminal device; `terminfo` describes capabilities. The shell uses
the former and a fixed modern protocol profile, with no terminfo dependency or
replacement database.

## Unix processes and executables

Each job runs in a process group within the existing session. For an interactive
terminal job, the shell makes that group the foreground group of its controlling
terminal. Background groups remain subject to terminal access rules. A noninteractive
shell still uses groups for cancellation and leaves terminal ownership alone.
[Architecture](architecture.md#process-launch-and-io) describes launch and handoff.

Tokio delivers signals and descriptor readiness to the coordinator. Before executing
a target, the helper restores signal dispositions and its signal mask. Canonical input
and inherited stdin use a worker that can wait on either the descriptor or a cancellation
pipe. The coordinator joins the worker before handing input to another reader. EOF,
interruption and read errors are distinct outcomes.

Script, configuration, module, and redirection opens use `O_NOCTTY` to prevent
accidental terminal acquisition. File modules must be regular files; opening with
`O_NONBLOCK` allows type validation to reject a FIFO without waiting for a writer. These
flags use the native [open
contract](https://pubs.opengroup.org/onlinepubs/9799919799/functions/open.html).

An executable name containing `/` is used as a path. Otherwise, Rill attempts `exec`
in each directory of the stage's PATH, in order. If PATH is unset, it uses `/usr/bin:/bin`.
Each empty component, including an entirely empty PATH, denotes the stage's working
directory. Missing candidates, non-directory path components and permission errors
allow the search to continue. If none succeeds, a permission error takes precedence
over a missing executable. Other errors end the search immediately.

Children receive the argument vector the program constructed. Rill passes `--` only
when supplied. The OS interprets a script's shebang, for example `#!/usr/bin/env rillsh`.
If the executable format is unrecognized, launch fails with ENOEXEC. A Rill source
file can also be run directly with `rillsh FILE`.

Installation provides `rillsh`. It leaves login-shell registration to the user.
Interactive startup reads Rill's own configuration as described below.

## Environment conventions

The shell copies the inherited environment into a session map. Names and values retain
their native bytes, including values that are empty or contain `=`. The first entry
for a valid name wins. Rill identifiers and environment names have separate namespaces.
`get_env` distinguishes an unset variable from a present, empty value. Changes made
with `set_env` or `unset_env` affect later launches.

`cd path` opens the destination relative to the session's directory and obtains its
physical absolute name before updating PWD. OLDPWD receives the previous directory's
physical name if available. Otherwise it is removed. A failure leaves the old
directory and environment in place. At startup PWD is unset if the current directory
has no physical name. The coordinator keeps an open directory descriptor so a session
change never alters the process-wide working directory.

Children inherit SHELL, locale variables and the umask. The shell treats IFS, CDPATH
and SHLVL as environment data and applies its own argument and directory rules.

## XDG storage

The xdg crate resolves the user's configuration and state directories. Rill adds the
`rillsh` application prefix and uses two files:

| Purpose | Default location                                                                  | Selection                                                                |
| ------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| Startup | `$XDG_CONFIG_HOME/rillsh/init.rill` (`$HOME/.config/rillsh/init.rill` by default) | Interactive only; `--config FILE` replaces it, `--no-config` disables it |
| History | `$XDG_STATE_HOME/rillsh/history` (`$HOME/.local/state/rillsh/history` by default) | Reedline's native file backend                                           |

Rill uses the process environment to locate these files. Changing a session variable
with `set_env` can affect child processes and prompt colors, but does not relocate
Rill's configuration or history. XDG_CONFIG_DIRS and XDG_DATA_DIRS supply no module
or startup search path.

The history directory `rillsh/` has mode `0700` and the history file has mode `0600`.
Rill leaves permissions on the parent state directory to the user.

## UTF-8, graphemes, and display width

Source and String values use UTF-8. Source spans count bytes. String comparisons use
Unicode scalar order with no normalization or locale collation. Numeric syntax and
JSON are locale independent. Bytes and Path preserve native OS data, including
non-UTF-8 arguments. Which pathnames a filesystem accepts depends on that filesystem.

Reedline moves the cursor by extended grapheme clusters. Rill tables truncate at
grapheme boundaries and measure terminal cells using `unicode-segmentation` and
`unicode-width`. Ariadne lays out source diagnostics. These units differ even for
ordinary text: a base letter and a combining accent occupy two Unicode scalars but
can be edited as one grapheme. Fonts and terminal emoji rendering can affect the
actual display width.

## Terminal profile and color

Rich editing requires a VT-compatible terminal, usable dimensions and standard streams
attached to the same terminal. Reedline owns cursor movement, line erasure and bracketed
paste. Rill does not maintain a terminal-brand allowlist or probe terminal identity.

An absent or empty TERM, `TERM=dumb`, unusable dimensions or redirected standard
streams select plain interaction. The shell reads canonical input from its controlling
terminal, prompts for incomplete input and diagnoses an unfinished entry at EOF. Both
modes use the execution parser.

With `--color=auto`, Rill enables color for a destination when it is a terminal,
TERM is set to a nonempty value other than `dumb`, and NO_COLOR is unset or empty.
`--color=always` forces color and `--color=never` suppresses it. These switches
affect generated styles independently of the rich editor's cursor controls.

When color is enabled, `COLORTERM=truecolor`, `COLORTERM=24bit` or a TERM ending in
`-direct` selects RGB. Otherwise a TERM ending in `-256color` selects 256 colors,
and the fallback is 16 colors. External commands control their own output.

Bracketed-paste mode is enabled while rich input is active and disabled before handoff,
suspension, or controlled exit. Raw input mode, signals, and restoration have one
session owner. Uncatchable SIGKILL/SIGSTOP cannot carry a cleanup guarantee; normal
termination and cancellation must restore the appropriate saved state.
