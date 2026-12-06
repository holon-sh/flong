//! The two reports flong sends a terminal while it works there:
//! [program status](https://www.superlogical.com/rex/docs/build/program-status) (OSC 7501)
//! and [program resume](https://www.superlogical.com/rex/docs/build/program-resume) (OSC 7577).
//! Terminals that know neither ignore both, as they ignore every unknown OSC.

use std::env;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use graviola::hashing::sha2::Sha256Context;

/// See [token environment variable](https://www.superlogical.com/rex/docs/build/program-resume#token-environment-variable).
pub const TOKEN: &str = "OSC7577_TOKEN";

/// See [limits](https://www.superlogical.com/rex/docs/build/program-status#limits).
const MESSAGE: usize = 2048;

/// See [limits](https://www.superlogical.com/rex/docs/build/program-resume#limits).
const RESUME: usize = 2048;

static RESUMABLE: AtomicBool = AtomicBool::new(false);

fn sequence(body: &str) -> String {
    format!("\x1b]{body}\x1b\\")
}

fn send(sequence: &str) {
    let mut stderr = io::stderr().lock();
    let _ = stderr
        .write_all(sequence.as_bytes())
        .and_then(|()| stderr.flush());
}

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
    let message = message.unwrap_or_default();
    send(&sequence(&format!("7501;state={state}:app=flong{message}")));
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

/// See [mac](https://www.superlogical.com/rex/docs/build/program-resume#mac-key).
fn signed(pairs: &str) -> Option<String> {
    let token = env::var(TOKEN).ok()?;
    let time = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let body = format!("pid={}:time={time}:{pairs}", std::process::id());
    let mut hash = Sha256Context::new();
    for bytes in [body.as_bytes(), b":", token.as_bytes()] {
        hash.update(bytes);
    }
    let mac: String = hash.finish().iter().map(|b| format!("{b:02x}")).collect();
    Some(sequence(&format!("7577;{body}:mac={mac}")))
}

/// Tells the terminal to run this command again, in this directory, if the
/// terminal restarts before flong finishes. Generating and checking are safe
/// to repeat. A command that cannot be reported is not.
pub fn resumable() {
    let (Ok(program), Ok(directory)) = (env::current_exe(), env::current_dir()) else {
        return;
    };
    let (Some(program), Some(directory)) = (program.to_str(), directory.to_str()) else {
        return;
    };
    let argv: Vec<String> = [program.to_owned()]
        .into_iter()
        .chain(env::args().skip(1))
        .collect();
    let mut words = argv.iter().map(String::as_str).chain([directory]);
    if words.any(|word| word.contains(char::is_control)) {
        return;
    }
    let argv: Vec<String> = argv.iter().map(|word| STANDARD.encode(word)).collect();
    let pairs = format!("argv={}:cwd={}", argv.join(","), STANDARD.encode(directory));
    if let Some(report) = signed(&pairs).filter(|report| report.len() <= RESUME) {
        send(&report);
        RESUMABLE.store(true, Ordering::SeqCst);
    }
}

/// Removes what [`resumable`] reported, once flong has finished or the user stopped it.
pub fn finished() {
    if RESUMABLE.swap(false, Ordering::SeqCst)
        && let Some(report) = signed("clear=1")
    {
        send(&report);
    }
}
