//! Interactive line editing for Rill. [`Editor`] combines Reedline's buffer and
//! history with Rill's parser, highlighter and completion queries. The session
//! supplies owned metadata and regains the terminal before evaluation starts.
pub mod completion;
mod history;
mod keys;
pub mod profile;
use nu_ansi_term::{Color, Style};
use profile::ColorDepth;
pub use reedline::Signal;
use reedline::{
    DefaultHinter, Highlighter, MenuBuilder, Prompt, PromptEditMode, PromptHistorySearch, Reedline,
    StyledText, ValidationResult, Validator,
};
use std::{
    borrow::Cow,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Maximum UTF-8 source bytes in one interactive entry.
pub const ENTRY_LIMIT: usize = 1024 * 1024;

/// A rich input session with a reusable buffer and parser-backed submission.
pub struct Editor {
    line: Option<Reedline>,
    control: Control,
    notifications: Notifications,
    color: ColorDepth,
    context: String,
    parsed: Arc<Mutex<Option<rill_syntax::ast::Module>>>,
}
impl Editor {
    /// Create an editor with parser-backed continuation and XDG state history.
    /// Unavailable storage produces one renderer-owned notice and keeps in-memory history.
    #[must_use]
    pub fn new(color: ColorDepth, notifications: Notifications) -> Self {
        let directories = xdg::BaseDirectories::with_prefix("rillsh");
        let control = Control::default();
        let history = directories
            .place_state_file("history")
            .and_then(|path| history::open(&path))
            .unwrap_or_else(|error| {
                let _ = notifications.try_print(format!(
                    "rillsh: persistent history unavailable; using in-memory history: {error}"
                ));
                history::SafeHistory::default()
            });
        let parsed = Arc::default();
        Self {
            line: Some(
                Reedline::create()
                    .use_bracketed_paste(true)
                    .with_quick_completions(true)
                    .with_break_signal(Arc::clone(&control.wake))
                    .with_external_printer(notifications.clone())
                    .with_history(Box::new(history))
                    .with_history_exclusion_prefix(Some(" ".into()))
                    .with_edit_mode(Box::new(keys::bindings()))
                    .with_menu(reedline::ReedlineMenu::EngineCompleter(Box::new(
                        reedline::ColumnarMenu::default()
                            .with_name("completion")
                            .with_input_mode(reedline::InputMode::FullBuffer),
                    )))
                    .with_validator(Box::new(Syntax(Arc::clone(&parsed))))
                    .with_highlighter(Box::new(Highlight(color)))
                    .with_hinter(Box::new(
                        DefaultHinter::default().with_style(Style::new().dimmed()),
                    ))
                    .with_ansi_colors(color.enabled()),
            ),
            control,
            notifications,
            color,
            context: String::new(),
            parsed,
        }
    }
    /// Refresh owned prompt metadata once, before entering the editor thread.
    pub fn set_context(&mut self, context: String) {
        self.context = context;
    }
    /// Transfer the validated AST when the submitted buffer has not changed.
    ///
    /// # Panics
    /// Panics if an earlier validator panic poisoned the shared cache.
    pub fn take_module(&mut self, source: &str) -> Option<rill_syntax::ast::Module> {
        self.parsed
            .lock()
            .expect("parser cache")
            .take()
            .filter(|module| module.source == source)
    }
    /// Copy the editable buffer without invoking validation or submission.
    #[must_use]
    pub fn buffer(&self) -> String {
        self.line
            .as_ref()
            .map_or_else(String::new, |line| line.current_buffer_contents().into())
    }
    /// Restore rejected syntax for explicit editing; this never submits the buffer.
    pub fn restore(&mut self, source: String) {
        if let Some(line) = &mut self.line {
            line.run_edit_commands(&[
                reedline::EditCommand::Clear,
                reedline::EditCommand::InsertString(source),
            ]);
        }
    }
    /// Apply the current session's color hints without replacing history or editing state.
    pub fn set_color(&mut self, color: ColorDepth) {
        if color != self.color {
            self.line = self.line.take().map(|line| {
                line.with_highlighter(Box::new(Highlight(color)))
                    .with_ansi_colors(color.enabled())
            });
            self.color = color;
        }
    }
    /// Start an entry with a fresh metadata channel, discarding earlier completion results.
    pub fn complete_with(&mut self, sender: tokio::sync::mpsc::Sender<completion::Request>) {
        self.line = self
            .line
            .take()
            .map(|line| line.with_completer(Box::new(completion::Completion::new(sender))));
    }
    /// Read one complete entry; Reedline finishes the display line for Ctrl+C and Ctrl+D.
    ///
    /// # Errors
    /// Reports terminal input or rendering failure.
    pub fn read(&mut self) -> io::Result<Signal> {
        let mut line = self
            .line
            .take()
            .ok_or_else(|| io::Error::other("editor state is already in use"))?;
        let result = match line.read_line(&RillPrompt(self.color, &self.context)) {
            Ok(Signal::ExternalBreak(buffer)) => {
                if !self.control.discard.swap(false, Ordering::Relaxed) {
                    self.line = Some(line);
                    return Ok(Signal::HostCommand("suspend".into()));
                }
                line.run_edit_commands(&[reedline::EditCommand::Clear]);
                line = line.with_immediately_accept(true);
                let result = line.read_line(&RillPrompt(self.color, &self.context));
                line = line.with_immediately_accept(false);
                result.map(|_| Signal::CtrlC(buffer))
            }
            result => result,
        };
        let result = match result {
            Ok(Signal::Success(source)) if source.len() > ENTRY_LIMIT => Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "entry exceeds the 1 MiB source limit",
            )),
            Ok(Signal::Success(source)) => {
                if !history::storable(&source) {
                    let _ = self.notifications.try_print("rillsh: entry omitted from history because its text cannot round-trip through the history format".into());
                }
                Ok(Signal::Success(source))
            }
            result => result,
        };
        self.line = Some(line);
        result
    }
    /// A signal-only handle; it never accesses the editor buffer from another thread.
    #[must_use]
    pub fn control(&self) -> Control {
        self.control.clone()
    }
}
/// Signal-only editor control; the coordinator never accesses its mutable buffer.
#[derive(Clone, Default)]
pub struct Control {
    wake: Arc<AtomicBool>,
    discard: Arc<AtomicBool>,
}
impl Control {
    /// Interrupt the active read, discarding the entry on cancellation only.
    pub fn interrupt(&self, discard: bool) {
        self.discard.store(discard, Ordering::Relaxed);
        self.wake.store(true, Ordering::Release);
    }
}
/// A nonblocking notification endpoint; it never writes over the active prompt.
#[derive(Clone)]
pub struct Notifications {
    sender: std::sync::mpsc::SyncSender<String>,
    printer: Arc<Mutex<reedline::ExternalPrinter<String>>>,
}
impl Default for Notifications {
    fn default() -> Self {
        let printer = reedline::ExternalPrinter::default();
        Self {
            sender: printer.sender(),
            printer: Arc::new(Mutex::new(printer)),
        }
    }
}
impl Notifications {
    /// Drain queued messages at a plain-input prompt boundary.
    pub fn drain(&self) -> impl Iterator<Item = String> + '_ {
        std::iter::from_fn(|| {
            self.printer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_line()
        })
    }
    /// Queue one message. A full queue leaves retry policy with the coordinator.
    #[must_use]
    pub fn try_print(&self, message: String) -> bool {
        self.sender.try_send(message).is_ok()
    }
}
impl reedline::ExternalOutput for Notifications {
    fn drain(&mut self) -> io::Result<Vec<String>> {
        Ok(Self::drain(self).collect())
    }
}

/// Resolve the user startup path without searching system directories or creating files.
/// The caller opens it and treats a missing file as an absent optional configuration.
#[must_use]
pub fn startup_file() -> Option<PathBuf> {
    xdg::BaseDirectories::with_prefix("rillsh").get_config_file("init.rill")
}
#[derive(Default)]
struct Syntax(Arc<Mutex<Option<rill_syntax::ast::Module>>>);
impl Validator for Syntax {
    fn validate(&self, line: &str) -> ValidationResult {
        let mut cached = self.0.lock().expect("parser cache");
        *cached = None;
        if line.len() > ENTRY_LIMIT {
            return ValidationResult::Complete;
        }
        match rill_syntax::parse("<input>", line) {
            Err(errors) if errors.iter().all(|error| error.incomplete) => {
                ValidationResult::Incomplete
            }
            Ok(module) => {
                *cached = Some(module);
                ValidationResult::Complete
            }
            Err(_) => ValidationResult::Complete,
        }
    }
}
struct Highlight(ColorDepth);
impl Highlighter for Highlight {
    fn highlight(&self, line: &str, _: usize) -> StyledText {
        use rill_syntax::token::Kind;
        let mut output = StyledText::new();
        if !self.0.enabled() || line.len() > ENTRY_LIMIT {
            output.push((Style::new(), line.into()));
            return output;
        }
        let tokens = rill_syntax::token::highlight_tokens(line);
        let mut position = 0;
        for token in tokens {
            if position != token.span.start {
                output.push((Style::new(), line[position..token.span.start].into()));
            }
            let color = match token.kind {
                Kind::String(_) => self.0.select(Color::Green, 114, (152, 195, 121)),
                Kind::Number(_) | Kind::True | Kind::False | Kind::Null => {
                    self.0.select(Color::Yellow, 173, (209, 154, 102))
                }
                Kind::Let
                | Kind::Fn
                | Kind::Rec
                | Kind::If
                | Kind::Then
                | Kind::Else
                | Kind::Match
                | Kind::Of
                | Kind::Do
                | Kind::With
                | Kind::Plan
                | Kind::Import
                | Kind::As
                | Kind::Export
                | Kind::Struct
                | Kind::Enum
                | Kind::And
                | Kind::Or
                | Kind::Not => self.0.select(Color::Purple, 176, (198, 120, 221)),
                Kind::Command | Kind::Pipe | Kind::ValuePipe | Kind::Redirect(_) => {
                    self.0.select(Color::Cyan, 73, (86, 182, 194))
                }
                _ => {
                    output.push((Style::new(), line[token.span.clone()].into()));
                    position = token.span.end;
                    continue;
                }
            };
            output.push((Style::new().fg(color), line[token.span.clone()].into()));
            position = token.span.end;
        }
        if position != line.len() {
            output.push((Style::new(), line[position..].into()));
        }
        output
    }
}
struct RillPrompt<'a>(ColorDepth, &'a str);
impl Prompt for RillPrompt<'_> {
    fn render_prompt_left(&self) -> Cow<'_, str> {
        if self.1.is_empty() {
            "rill".into()
        } else {
            format!("{}\nrill", self.1).into()
        }
    }
    fn render_prompt_right(&self) -> Cow<'_, str> {
        "".into()
    }
    fn render_prompt_indicator(&self, _: PromptEditMode) -> Cow<'_, str> {
        "> ".into()
    }
    fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> {
        "... ".into()
    }
    fn render_prompt_history_search_indicator(&self, search: PromptHistorySearch) -> Cow<'_, str> {
        let label = match search.status {
            reedline::PromptHistorySearchStatus::Passing => "history",
            reedline::PromptHistorySearchStatus::Failing => "history (no match)",
        };
        format!("{label} '{}': ", search.term.escape_debug()).into()
    }
    fn get_prompt_color(&self) -> Color {
        self.0.select(Color::Blue, 75, (97, 175, 239))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_and_plain_prompts_share_pending_notifications() {
        let plain = Notifications::default();
        let mut rich = plain.clone();
        assert!(plain.try_print("first".into()));
        assert!(plain.try_print("second".into()));
        assert_eq!(
            reedline::ExternalOutput::drain(&mut rich).unwrap(),
            ["first", "second"]
        );
        assert!(rich.try_print("third".into()));
        drop(rich);
        assert_eq!(plain.drain().collect::<Vec<_>>(), ["third"]);
    }

    #[test]
    fn only_complete_valid_input_is_retained_for_submission() {
        let syntax = Syntax::default();
        for rejected in [
            "let value =".into(),
            "1 + )".into(),
            " ".repeat(ENTRY_LIMIT + 1),
        ] {
            syntax.validate("40 + 2");
            assert_eq!(syntax.0.lock().unwrap().as_ref().unwrap().source, "40 + 2");
            syntax.validate(&rejected);
            assert!(syntax.0.lock().unwrap().is_none());
        }
    }

    #[test]
    fn highlighting_preserves_source_in_every_color_mode() {
        for depth in [
            ColorDepth::Plain,
            ColorDepth::Ansi16,
            ColorDepth::Ansi256,
            ColorDepth::TrueColor,
        ] {
            for source in [
                "",
                "  ",
                "let x = \"\u{754c}\"\n# comment\nx |> string",
                "^printf '%s' $x",
                "\"unfinished",
            ] {
                let styled = Highlight(depth).highlight(source, source.len());
                assert_eq!(styled.raw_string(), source);
                if depth == ColorDepth::Plain {
                    assert_eq!(styled.render_simple(), source);
                }
            }
        }
    }

    #[test]
    fn history_search_reports_no_match_and_escapes_the_query() {
        let prompt = RillPrompt(ColorDepth::Plain, "");
        let search = PromptHistorySearch::new(
            reedline::PromptHistorySearchStatus::Failing,
            "missing\n\u{1b}".into(),
        );
        let rendered = prompt.render_prompt_history_search_indicator(search);
        assert!(rendered.contains("no match"));
        assert!(!rendered.chars().any(char::is_control));
    }

    #[test]
    fn continuation_uses_language_syntax() {
        for source in ["{ x =>", "let value =", "^printf $("] {
            assert!(
                matches!(
                    Syntax::default().validate(source),
                    ValidationResult::Incomplete
                ),
                "{source}"
            );
        }
        for source in ["map", "let value = 1", "1 + )"] {
            assert!(
                matches!(
                    Syntax::default().validate(source),
                    ValidationResult::Complete
                ),
                "{source}"
            );
        }
    }
}
