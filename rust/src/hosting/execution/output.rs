use std::{
    cell::{Cell, RefCell},
    io::{self, IsTerminal, Write},
    process::ExitCode,
};

use cli_engine::{Cli, CommandContext, CommandResult, Envelope, NextAction};
use hosting_client::types::Execution;
use serde_json::{Value, json};

use super::errors::safe_issue;

#[derive(Default)]
struct ProcessOutput {
    exit: Cell<Option<u8>>,
    human: RefCell<Option<HumanOutput>>,
    escape_stdout: Cell<Option<TerminalEscape>>,
    announcing: Cell<bool>,
}

struct HumanOutput {
    stdout: Option<String>,
    stderr: Option<String>,
    diagnostics: String,
}

#[derive(Clone, Copy)]
enum TerminalEscape {
    Human,
    Json,
    Toon,
}

tokio::task_local! {
    static PROCESS_OUTPUT: ProcessOutput;
}

/// The engine renders successful results to stdout and derives the exit code
/// from the success/error envelope. Hosting needs the result even for a failed
/// remote run, and has two independent captured streams in human mode.
pub(crate) async fn execute(cli: &Cli) -> io::Result<ExitCode> {
    PROCESS_OUTPUT
        .scope(ProcessOutput::default(), async {
            let shutdown = shutdown_signal();
            tokio::pin!(shutdown);
            let mut stdout = ProcessStdout::default();
            let engine_code = cli
                .execute_from_until_signal(
                    std::env::args_os(),
                    &mut stdout,
                    &mut ProcessStderr,
                    &mut shutdown,
                )
                .await?;
            if engine_code != ExitCode::SUCCESS {
                return Ok(engine_code);
            }
            let (exit, human, escape) = PROCESS_OUTPUT.with(|process| {
                (
                    process.exit.get(),
                    process.human.take(),
                    process.escape_stdout.get(),
                )
            });
            if human.is_some() || !stdout.buffered.is_empty() {
                let write = write_detached(move || write_final(human, stdout.buffered, escape))?;
                tokio::select! {
                    result = write => result.map_err(io::Error::other)??,
                    () = &mut shutdown => return Ok(ExitCode::from(130)),
                }
            }
            Ok(exit.map_or(engine_code, ExitCode::from))
        })
        .await
}

// Keep the same signal future active for both the handler and final writes.
async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    if let Ok(mut sigterm) =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! {
            _ = ctrl_c => {},
            _ = sigterm.recv() => {},
        }
        return;
    }
    let _ = ctrl_c.await;
}

fn write_final(
    human: Option<HumanOutput>,
    rendered: Vec<u8>,
    escape: Option<TerminalEscape>,
) -> io::Result<()> {
    let mut stdout = io::stdout();
    if let Some(human) = human {
        let mut stderr = io::stderr();
        if let Some(text) = human.stdout {
            write_captured(&mut stdout, &text, stdout_is_terminal())?;
        }
        if let Some(text) = human.stderr {
            write_captured(&mut stderr, &text, io::stderr().is_terminal())?;
        }
        stderr.write_all(human.diagnostics.as_bytes())?;
        return stderr.flush();
    }
    // The buffered result has already been projected and rendered by the engine.
    if let Some(format) = escape
        && stdout_is_terminal()
        && let Ok(text) = std::str::from_utf8(&rendered)
    {
        stdout.write_all(escape_rendered(text, format).as_bytes())?;
    } else {
        stdout.write_all(&rendered)?;
    }
    stdout.flush()
}

#[derive(Default)]
struct ProcessStdout {
    buffered: Vec<u8>,
}

impl Write for ProcessStdout {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        PROCESS_OUTPUT.with(|process| {
            if process.human.borrow().is_some() {
                return Ok(bytes.len());
            }
            if process.escape_stdout.get().is_some() {
                self.buffered.write(bytes)
            } else {
                io::stdout().write(bytes)
            }
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        if PROCESS_OUTPUT.with(|process| process.escape_stdout.get().is_some()) {
            Ok(())
        } else {
            io::stdout().flush()
        }
    }
}

struct ProcessStderr;

impl Write for ProcessStderr {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if acceptance_write_pending() {
            // The handler was interrupted during a blocked write. Trying to
            // print the interruption through the same pipe would block too.
            return Ok(bytes.len());
        }
        io::stderr().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        if acceptance_write_pending() {
            return Ok(());
        }
        io::stderr().flush()
    }
}

pub(crate) fn acceptance_write_pending() -> bool {
    PROCESS_OUTPUT
        .try_with(|process| process.announcing.get())
        .unwrap_or(false)
}

pub(crate) fn protect_terminal_stdout(output_format: &str) {
    let format = match output_format {
        "human" => TerminalEscape::Human,
        "toon" => TerminalEscape::Toon,
        _ => TerminalEscape::Json,
    };
    let _ = PROCESS_OUTPUT.try_with(|process| process.escape_stdout.set(Some(format)));
}

pub(super) fn set_exit(code: u8) {
    let _ = PROCESS_OUTPUT.try_with(|process| process.exit.set(Some(code)));
}

pub(super) async fn announce(id: &str, resume: &NextAction) -> io::Result<()> {
    let text = render_diagnostic(
        json!({"executionId": id}),
        &[],
        std::slice::from_ref(resume),
    );
    let received = write_detached(move || {
        let mut stderr = io::stderr().lock();
        stderr.write_all(text.as_bytes())?;
        stderr.flush()
    })?;
    let _ = PROCESS_OUTPUT.try_with(|process| process.announcing.set(true));
    let result = received.await;
    let _ = PROCESS_OUTPUT.try_with(|process| process.announcing.set(false));
    result.map_err(io::Error::other)?
}

fn write_detached(
    write: impl FnOnce() -> io::Result<()> + Send + 'static,
) -> io::Result<tokio::sync::oneshot::Receiver<io::Result<()>>> {
    let (sent, received) = tokio::sync::oneshot::channel();
    // A detached OS thread leaves the signal handler runnable when a pipe
    // blocks. A Tokio blocking task would hold up process shutdown.
    std::thread::Builder::new().spawn(move || {
        let _ = sent.send(write());
    })?;
    Ok(received)
}

fn render_diagnostic(data: Value, warnings: &[String], actions: &[NextAction]) -> String {
    let mut envelope = Envelope::success(data, "gddy");
    envelope.warnings = warnings.to_vec();
    envelope.next_actions = actions.to_vec();
    cli_engine::render_human(&envelope)
}

pub(super) fn terminal(
    ctx: &CommandContext,
    run: Execution,
    captured: [Option<String>; 2],
    warnings: Vec<String>,
    resume: Option<NextAction>,
) -> CommandResult {
    let issue = verdict_issue(&run);
    let exit = match (run.status.as_ref().map(|s| s.0.as_str()), issue) {
        (Some("COMPLETED"), _) => 0,
        (_, Some("COMMAND_NON_ZERO_EXIT")) => 10,
        (_, Some("POLICY_REJECTED")) => 11,
        _ => 12,
    };
    let actions: Vec<_> = resume.into_iter().collect();
    let [stdout, stderr] = captured;
    // An explicit projection uses the same result as structured output.
    // Raw pipes are for the ordinary human view of the whole run.
    let middleware = &ctx.middleware;
    let fields = middleware.fields.trim();
    let projected = !fields.is_empty() && !matches!(fields, "all" | "*")
        || !middleware.expr.is_empty()
        || !middleware.filter.is_empty()
        || middleware.limit > 0
        || middleware.offset > 0;
    if middleware.output_format == "human" && !projected && PROCESS_OUTPUT.try_with(|process| {
        let diagnostics = render_diagnostic(json!({
            "executionId": run.execution_id, "status": run.status, "exitCode": run.exit_code,
            "issue": issue,
        }), &warnings, &actions);
        process.human.replace(Some(HumanOutput { stdout: stdout.clone(), stderr: stderr.clone(), diagnostics }));
    }).is_ok() {
        set_exit(exit);
        return CommandResult::new(Value::Null);
    }

    let mut execution = run;
    // The API marks command and inputs write-only. Never pass echoed values or
    // arbitrary text in an execution error through as part of its verdict.
    execution.command = None;
    execution.inputs.clear();
    execution.error = None;
    let mut execution = json!(execution);
    if let Some(issue) = issue {
        execution["error"] = json!({"details": [{"issue": issue}]});
    }
    let mut result = CommandResult::new(json!({
        "executionId": execution["executionId"], "status": execution["status"],
        "execution": execution, "stdout": stdout, "stderr": stderr,
    }))
    .with_next_actions(actions);
    result.metadata.warnings = warnings;
    set_exit(exit);
    result
}

fn verdict_issue(run: &Execution) -> Option<&'static str> {
    run.error
        .as_ref()?
        .details
        .as_ref()?
        .iter()
        .find_map(|detail| safe_issue(detail.issue.as_deref()?))
}

fn stdout_is_terminal() -> bool {
    io::stdout().is_terminal()
}

fn write_captured(out: &mut impl Write, text: &str, terminal: bool) -> io::Result<()> {
    if terminal {
        out.write_all(escaped(text).as_bytes())?;
    } else {
        out.write_all(text.as_bytes())?;
    }
    out.flush()
}

fn escaped(text: &str) -> String {
    escape_rendered(text, TerminalEscape::Human)
}

fn needs_terminal_escape(ch: char) -> bool {
    (ch.is_control() && !matches!(ch, '\n' | '\t'))
        || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn escape_rendered(text: &str, format: TerminalEscape) -> String {
    match format {
        TerminalEscape::Toon => escape_toon(text),
        TerminalEscape::Json => escape_text(text, false),
        TerminalEscape::Human => escape_text(text, true),
    }
}

fn escape_text(text: &str, human: bool) -> String {
    use std::fmt::Write as _;
    let mut safe = String::with_capacity(text.len());
    for ch in text.chars() {
        if needs_terminal_escape(ch) {
            let code = u32::from(ch);
            // Raw characters covered by this check occur only inside JSON
            // strings, and all fit in a single four-digit Unicode escape.
            let _ = if human {
                write!(safe, "\\u{{{code:x}}}")
            } else {
                write!(safe, "\\u{code:04x}")
            };
        } else {
            safe.push(ch);
        }
    }
    safe
}

fn escape_toon(text: &str) -> String {
    if !text.chars().any(needs_terminal_escape) {
        return text.to_owned();
    }
    // The encoder already escapes control characters with JSON escapes.
    // Raw bidi controls can still occur in quoted or bare strings. Quote a
    // bare token before adding its escape so the decoded value is preserved.
    let mut output = String::with_capacity(text.len());
    let mut quoted = false;
    let mut start = 0;
    let mut chars = text.char_indices();
    while let Some((index, ch)) = chars.next() {
        match (quoted, ch) {
            (true, '\\') => {
                let _ = chars.next();
            }
            (true, '"') => {
                output.push_str(&escape_text(&text[start..index], false));
                output.push(ch);
                start = index + 1;
                quoted = false;
            }
            (false, '"' | '\n' | ',' | ':' | '[' | ']' | '{' | '}') => {
                append_toon_token(&mut output, &text[start..index]);
                output.push(ch);
                start = index + 1;
                quoted = ch == '"';
            }
            _ => {}
        }
    }
    append_toon_token(&mut output, &text[start..]);
    output
}

fn append_toon_token(output: &mut String, token: &str) {
    if !token.chars().any(needs_terminal_escape) {
        output.push_str(token);
        return;
    }
    // Leading indentation and a list-entry dash belong to the TOON syntax.
    let trimmed = token.trim_start();
    let value = trimmed.strip_prefix("- ").unwrap_or(trimmed);
    output.push_str(&token[..token.len() - value.len()]);
    output.push('"');
    output.push_str(&escape_text(value, false));
    output.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_terminal_controls_and_preserves_piped_text() {
        let captured = "\u{1b}[2J\nrow\ttext\r\u{9b}1m";
        let mut pipe = Vec::new();
        write_captured(&mut pipe, captured, false).expect("write to pipe");
        assert_eq!(pipe, captured.as_bytes());
        let mut terminal = Vec::new();
        write_captured(&mut terminal, captured, true).expect("write to terminal");
        assert_eq!(terminal, b"\\u{1b}[2J\nrow\ttext\\u{d}\\u{9b}1m");
    }

    #[test]
    fn escaped_terminal_json_round_trips_keys_and_values() {
        let data = json!({"key\u{9b}": "before\u{202e}after", r"literal\u202e": "\u{7}"});
        let original = serde_json::to_string_pretty(&data).expect("serialize result");
        assert!(original.contains('\u{9b}') && original.contains('\u{202e}'));
        let terminal = escape_rendered(&original, TerminalEscape::Json);
        assert!(!terminal.chars().any(needs_terminal_escape));
        assert_eq!(
            serde_json::from_str::<Value>(&terminal).expect("valid terminal JSON"),
            data
        );
    }
}
