//! [Program status](https://www.superlogical.com/rex/docs/build/program-status) (OSC 7501):
//! what flong tells a terminal it is doing. Terminals that do not know it
//! ignore it, as they ignore every unknown OSC.
//!
//! flong does not send [program resume](https://www.superlogical.com/rex/docs/build/program-resume)
//! reports: what a run reads depends on its environment (`PATH`, a virtual
//! environment, a server's token, where stdout goes), and a program whose
//! target depends on its environment should not report.

use std::io::{self, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// See [limits](https://www.superlogical.com/rex/docs/build/program-status#limits).
const MESSAGE: usize = 2048;

/// One line of at most [`MESSAGE`] bytes with no control characters, in base64.
fn line(text: &str) -> String {
    let mut line: String = text
        .chars()
        .map(|rune| if rune.is_control() { ' ' } else { rune })
        .collect();
    let mut end = line.len().min(MESSAGE);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    line.truncate(end);
    STANDARD.encode(line)
}

/// See [states](https://www.superlogical.com/rex/docs/build/program-status#states).
fn status(state: &str, message: Option<&str>) {
    let message = message.map(|text| format!(":msg={}", line(text)));
    let report = format!(
        "\x1b]7501;state={state}:app=flong{}\x1b\\",
        message.unwrap_or_default()
    );
    let mut stderr = io::stderr().lock();
    let _ = stderr
        .write_all(report.as_bytes())
        .and_then(|()| stderr.flush());
}

pub fn working(message: &str) {
    status("working", Some(message));
}

pub fn done(message: &str) {
    status("done", Some(message));
}

pub fn error(message: &str) {
    status("error", Some(message));
}

pub fn idle() {
    status("idle", None);
}
