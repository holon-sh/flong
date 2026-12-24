//! What flong shows a person at a terminal: cargo-style status lines,
//! spinners and colors, and [program status](https://www.superlogical.com/rex/docs/build/program-status)
//! (OSC 7501) reports. Terminals that do not know OSC 7501 ignore it, as they
//! ignore every unknown OSC. A stream that flong does not style gets exactly
//! the bytes it got before flong styled anything.
//!
//! flong does not send [program resume](https://www.superlogical.com/rex/docs/build/program-resume)
//! reports: what a run reads depends on its environment (`PATH`, a virtual
//! environment, a server's token, where stdout goes), and a program whose
//! target depends on its environment should not report.

use std::fmt::Display;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anstream::{AutoStream, ColorChoice};
use anstyle::{AnsiColor, Style};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use indicatif::{ProgressBar, ProgressStyle};
use signal_hook::consts::{SIGCHLD, SIGHUP, SIGINT, SIGQUIT, SIGTERM};
use signal_hook::iterator::Signals;
use signal_hook::low_level::emulate_default_handler;

use crate::{Failure, server};

/// See [limits](https://www.superlogical.com/rex/docs/build/program-status#limits).
const OSC_MESSAGE: usize = 2048;

/// Emits an OSC 7501 [state](https://www.superlogical.com/rex/docs/build/program-status#states) report.
fn osc(state: &str, message: Option<&str>) {
    let message = message.map(|text| {
        let mut line: String = text
            .chars()
            .map(|rune| if rune.is_control() { ' ' } else { rune })
            .collect();
        line.truncate(line.floor_char_boundary(OSC_MESSAGE));
        format!(":msg={}", STANDARD.encode(line))
    });
    let report = format!(
        "\x1b]7501;state={state}:app=flong{}\x1b\\",
        message.unwrap_or_default()
    );
    let mut stderr = io::stderr().lock();
    let _ = stderr
        .write_all(report.as_bytes())
        .and_then(|()| stderr.flush());
}

const ERROR: Style = AnsiColor::Red.on_default().bold();
const WARNING: Style = AnsiColor::Yellow.on_default().bold();
const DONE: Style = AnsiColor::Green.on_default().bold();
const BUSY: Style = AnsiColor::Cyan.on_default().bold();
const NAME: Style = Style::new().bold();

/// Bubble Tea's MiniDot spinner at its 12 frames a second; the last frame is never drawn.
const FRAMES: [&str; 11] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏", ""];
const FRAME: Duration = Duration::from_millis(1000 / 12);

struct Streams {
    /// stderr is a terminal: flong shows spinners and status lines and sends reports.
    live: bool,
    stdout_on_screen: bool,
    styled_stdout: bool,
    styled_stderr: bool,
}

/// Colors follow `NO_COLOR`, `CLICOLOR_FORCE`, `CLICOLOR` and `TERM` as cargo's do.
fn streams() -> &'static Streams {
    static STREAMS: OnceLock<Streams> = OnceLock::new();
    STREAMS.get_or_init(|| {
        let dumb = std::env::var_os("TERM").is_some_and(|term| term == "dumb");
        Streams {
            live: io::stderr().is_terminal() && !dumb,
            stdout_on_screen: io::stdout().is_terminal(),
            styled_stdout: AutoStream::choice(&io::stdout()) != ColorChoice::Never,
            styled_stderr: AutoStream::choice(&io::stderr()) != ColorChoice::Never,
        }
    })
}

/// The spinner on screen, if any.
static SPINNER: Mutex<Option<ProgressBar>> = Mutex::new(None);

pub fn live() -> bool {
    streams().live
}

fn paint(styled: bool, style: Style, text: impl Display) -> String {
    if styled {
        format!("{style}{text}{style:#}")
    } else {
        text.to_string()
    }
}

fn verb(style: Style, verb: &str) -> String {
    paint(streams().styled_stderr, style, format!("{verb:>12}"))
}

/// Runs a command, telling the terminal what it is doing. A signal that ends
/// flong first ends the server it is listing.
pub fn session(work: impl FnOnce() -> Result<String, Failure>) -> Result<(), Failure> {
    // A parent may leave SIGCHLD ignored across [exec](https://pubs.opengroup.org/onlinepubs/9799919799/functions/exec.html),
    // and then a child that ends cannot be waited for. A handler for it undoes that.
    if let Ok(mut signals) = Signals::new([SIGCHLD, SIGHUP, SIGINT, SIGQUIT, SIGTERM]) {
        thread::spawn(move || {
            if let Some(signal) = signals.forever().find(|&signal| signal != SIGCHLD) {
                let _stopped = server::stop(&["TERM", "KILL"]);
                if streams().live {
                    let _ = io::stderr().write_all(b"\r\x1b[2K");
                    osc("idle", None);
                }
                let _ = emulate_default_handler(signal);
            }
        });
    }
    let outcome = work();
    if streams().live {
        match &outcome {
            Ok(summary) => osc("done", Some(summary)),
            Err(failure) => osc("error", Some(&failure.message)),
        }
    }
    outcome.map(drop)
}

/// Prints a status line such as `   Generated clients/orders`, on a terminal only.
pub fn status(done: &str, message: impl Display) {
    if streams().live {
        let _ = writeln!(io::stderr(), "{} {message}", verb(DONE, done));
    }
}

/// Shows a spinner while `work` runs, on a terminal only.
pub fn spin<T>(doing: &str, message: impl Display, work: impl FnOnce() -> T) -> T {
    if !streams().live {
        return work();
    }
    let message = message.to_string();
    osc("working", Some(&format!("{doing} {message}")));
    let frames = FRAMES.map(|frame| paint(streams().styled_stderr, BUSY, frame));
    let style = ProgressStyle::with_template("{prefix} {msg} {spinner}")
        .expect("the spinner's template parses")
        .tick_strings(&frames.each_ref().map(String::as_str));
    let spinner = ProgressBar::new_spinner()
        .with_style(style)
        .with_prefix(verb(BUSY, doing))
        .with_message(message);
    spinner.enable_steady_tick(FRAME);
    *SPINNER.lock().expect("the spinner is not poisoned") = Some(spinner.clone());
    let done = work();
    spinner.finish_and_clear();
    SPINNER.lock().expect("the spinner is not poisoned").take();
    done
}

/// A longer line is copied in parts, so that it cannot fill flong's memory.
const LONGEST: u64 = 1 << 20;

/// Copies what a child writes, a line at a time, above the spinner.
pub fn forward(from: impl Read + Send + 'static, to_stdout: bool) -> JoinHandle<()> {
    thread::spawn(move || {
        let (mut from, mut line) = (BufReader::new(from), Vec::new());
        while from
            .by_ref()
            .take(LONGEST)
            .read_until(b'\n', &mut line)
            .is_ok_and(|read| read > 0)
        {
            let write = || {
                let _ = match to_stdout {
                    true => io::stdout().write_all(&line),
                    false => io::stderr().write_all(&line),
                };
            };
            match SPINNER.lock().ok().and_then(|shown| shown.clone()) {
                Some(spinner) => spinner.suspend(write),
                None => write(),
            }
            line.clear();
        }
    })
}

/// Runs a checker, with a spinner on a terminal. What it writes to the
/// screen goes above the spinner; stdout sent elsewhere goes there directly.
pub fn run(doing: &str, message: impl Display, command: &mut Command) -> io::Result<ExitStatus> {
    if !streams().live {
        return command.status();
    }
    spin(doing, message, || {
        let stdout = match streams().stdout_on_screen {
            true => Stdio::piped(),
            false => Stdio::inherit(),
        };
        let mut child = command.stdout(stdout).stderr(Stdio::piped()).spawn()?;
        let forwarded = [
            child.stdout.take().map(|stdout| forward(stdout, true)),
            child.stderr.take().map(|stderr| forward(stderr, false)),
        ];
        let status = child.wait();
        for forwarding in forwarded.into_iter().flatten() {
            let _ = forwarding.join();
        }
        status
    })
}

/// One finding of `flong check -s`, a line on stdout.
pub fn finding(server: &str, message: &str, spec: &str) -> String {
    if streams().styled_stdout {
        let warning = paint(true, WARNING, "warning:");
        format!(
            "{warning} {}: {message}; see {spec}\n",
            paint(true, NAME, server)
        )
    } else {
        format!("{server}: {message}; see {spec}\n")
    }
}

/// `1 finding`, `2 findings`.
pub fn count(count: usize, noun: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{plural}")
}

/// Why flong stopped, on stderr.
pub fn error(message: &str) {
    let styled = streams().styled_stderr;
    let prefix = paint(styled, ERROR, if styled { "error:" } else { "flong:" });
    let _ = writeln!(io::stderr(), "{prefix} {message}");
}
