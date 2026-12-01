use std::cell::Cell;
use std::fmt::{self, Write};
use std::rc::Rc;

pub const ANSWER_LIMIT: usize = (128 << 20) - 8;

#[derive(Clone)]
pub struct Room(Rc<Cell<usize>>);

impl Room {
    pub fn new() -> Room {
        Room(Rc::new(Cell::new(ANSWER_LIMIT)))
    }

    pub fn text(&self) -> Text {
        Text {
            text: String::new(),
            room: self.clone(),
        }
    }

    pub fn line(&self, line: fmt::Arguments) -> Result<Text, fmt::Error> {
        let mut text = self.text();
        text.write_fmt(line)?;
        Ok(text)
    }
}

pub struct Text {
    text: String,
    room: Room,
}

impl Text {
    pub fn push_str(&mut self, text: &str) -> fmt::Result {
        let Room(room) = &self.room;
        room.set(room.get().checked_sub(text.len()).ok_or(fmt::Error)?);
        self.text.push_str(text);
        Ok(())
    }

    pub fn push(&mut self, rune: char) -> fmt::Result {
        self.push_str(rune.encode_utf8(&mut [0; 4]))
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn keep(self) -> String {
        self.text
    }

    pub fn release(self) -> String {
        let Room(room) = &self.room;
        room.set(room.get() + self.text.len());
        self.text
    }
}

impl Write for Text {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.push_str(text)
    }
}
