//! The `.qslog` format: every message in a few bytes, with categories and recent messages by number.
//!
//! Ported from src/core/logging.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::HashMap;

use super::ring::RingBuffer;
use super::{CategoryFilter, Level, LogMessage};
use crate::qt::time::DateTime;

pub const LOG_VERSION: u8 = 2;

const REGISTER_CATEGORY: u32 = 0;
const RECENT_MESSAGE_SHORT: u32 = 1;
const RECENT_MESSAGE_LONG: u32 = 2;
const BEGIN_CATEGORIES: u32 = 3;

const RECENT_MESSAGES: usize = 256;
/// The time field of a message is followed by the seconds since the last one.
const TIME_DELTA: u8 = 0x1d;
/// The time field of a message is followed by the seconds since 1970.
const TIME_EPOCH: u8 = 0x1e;
const FATAL: u8 = 0xff;

pub struct EncodedLogWriter {
    categories: HashMap<String, u16>,
    last_time: i64,
    recent: RingBuffer<LogMessage>,
}

impl Default for EncodedLogWriter {
    fn default() -> Self {
        Self { categories: HashMap::new(), last_time: 0, recent: RingBuffer::new(RECENT_MESSAGES) }
    }
}

impl EncodedLogWriter {
    pub fn header() -> [u8; 1] {
        [LOG_VERSION]
    }

    /// Appends a message. The filter is stored with the category the first time it appears.
    pub fn write(&mut self, out: &mut Vec<u8>, message: &LogMessage, filter: CategoryFilter) {
        let index = self.recent.index_of(message);
        self.recent.push(message.clone());

        // The format can't go back in time, so messages after the clock was set back keep the last time.
        let time = message.time.secs().max(self.last_time);
        let delta = time - self.last_time;
        self.last_time = time;

        if let Some(index) = index {
            if delta < 16 && index < 16 {
                out.extend([RECENT_MESSAGE_SHORT as u8, index as u8 | (delta as u8) << 4]);
            } else {
                out.extend([RECENT_MESSAGE_LONG as u8, index as u8]);
                write_varint(out, u32::try_from(delta).unwrap_or(u32::MAX));
            }
            return;
        }

        let category = self.category(out, &message.category, filter);
        write_varint(out, category.into());

        let kind = match message.level {
            Level::Debug => 0,
            Level::Info => 1,
            Level::Warning => 2,
            Level::Critical => 3,
            Level::Fatal => {
                out.push(FATAL);
                out.extend(time.to_le_bytes());
                write_string(out, message.body.as_bytes());
                return;
            }
        };
        if delta < TIME_DELTA.into() {
            out.push(kind | (delta as u8) << 3);
        } else if delta < 0xffff {
            out.push(kind | TIME_DELTA << 3);
            write_varint(out, delta as u32);
        } else {
            out.push(kind | TIME_EPOCH << 3);
            out.extend(time.to_le_bytes());
        }
        write_string(out, message.body.as_bytes());
    }

    fn category(&mut self, out: &mut Vec<u8>, name: &str, filter: CategoryFilter) -> u16 {
        if let Some(id) = self.categories.get(name) {
            return *id;
        }
        out.push(REGISTER_CATEGORY as u8);
        write_string(out, name.as_bytes());
        out.push(filter.bits());

        let id = (self.categories.len() as u16).wrapping_add(BEGIN_CATEGORIES as u16);
        self.categories.insert(name.to_owned(), id);
        id
    }
}

fn write_varint(out: &mut Vec<u8>, n: u32) {
    match n {
        0..0xff => out.push(n as u8),
        0xff..0xffff => {
            out.push(0xff);
            out.extend((n as u16).to_le_bytes());
        }
        _ => {
            out.extend([0xff; 3]);
            out.extend(n.to_le_bytes());
        }
    }
}

fn write_string(out: &mut Vec<u8>, bytes: &[u8]) {
    write_varint(out, bytes.len() as u32);
    out.extend(bytes);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The log was written by another version of the format.
    Version(u8),
    /// The data can't be a log.
    Corrupt,
}

/// A message, and the filter its category had when it was written.
#[derive(Clone, Debug)]
pub struct DecodedMessage {
    pub message: LogMessage,
    pub filter: CategoryFilter,
}

/// Reads a log as its bytes arrive.
pub struct EncodedLogReader {
    data: Vec<u8>,
    position: usize,
    has_header: bool,
    categories: Vec<(String, CategoryFilter)>,
    last_time: i64,
    recent: RingBuffer<DecodedMessage>,
}

impl Default for EncodedLogReader {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            position: 0,
            has_header: false,
            categories: Vec::new(),
            last_time: 0,
            recent: RingBuffer::new(RECENT_MESSAGES),
        }
    }
}

/// Ends in `None` where the data does.
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn bytes(&mut self, length: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(bytes)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.bytes(N)?.try_into().ok()
    }

    fn u8(&mut self) -> Option<u8> {
        self.array().map(|[b]| b)
    }

    fn varint(&mut self) -> Option<u32> {
        let first = self.u8()?;
        if first != 0xff {
            return Some(first.into());
        }
        match u16::from_le_bytes(self.array()?) {
            0xffff => self.array().map(u32::from_le_bytes),
            short => Some(short.into()),
        }
    }

    fn string(&mut self) -> Option<String> {
        let length = self.varint()?;
        self.bytes(length as usize).map(|b| String::from_utf8_lossy(b).into_owned())
    }
}

enum Step {
    Category(String, CategoryFilter),
    Message(DecodedMessage, i64),
}

impl EncodedLogReader {
    pub fn push(&mut self, data: &[u8]) {
        self.data.drain(..self.position);
        self.position = 0;
        self.data.extend(data);
    }

    /// What was pushed but is no whole message yet.
    pub fn remaining(&self) -> &[u8] {
        &self.data[self.position..]
    }

    pub fn has_header(&self) -> bool {
        self.has_header
    }

    /// The next message, or nothing until more data is pushed.
    pub fn read_message(&mut self) -> Result<Option<DecodedMessage>, DecodeError> {
        if !self.has_header {
            match self.remaining().first() {
                None => return Ok(None),
                Some(&LOG_VERSION) => {}
                Some(&version) => return Err(DecodeError::Version(version)),
            }
            self.has_header = true;
            self.position += 1;
        }
        loop {
            let mut cursor = Cursor(self.remaining());
            let Some(step) = self.step(&mut cursor)? else { return Ok(None) };
            self.position = self.data.len() - cursor.0.len();
            match step {
                Step::Category(name, filter) => self.categories.push((name, filter)),
                Step::Message(message, time) => {
                    self.last_time = time;
                    self.recent.push(message.clone());
                    return Ok(Some(message));
                }
            }
        }
    }

    fn step(&self, cursor: &mut Cursor<'_>) -> Result<Option<Step>, DecodeError> {
        let Some(op) = cursor.varint() else { return Ok(None) };
        match op {
            REGISTER_CATEGORY => Ok(category(cursor)),
            RECENT_MESSAGE_SHORT | RECENT_MESSAGE_LONG => {
                let Some((index, delta)) = recent(cursor, op) else { return Ok(None) };
                let time = self.last_time.saturating_add(delta.into());
                let mut decoded = self.recent.get(index.into()).ok_or(DecodeError::Corrupt)?.clone();
                decoded.message.time = DateTime::from_secs(time);
                Ok(Some(Step::Message(decoded, time)))
            }
            _ => {
                let (category, filter) =
                    self.categories.get((op - BEGIN_CATEGORIES) as usize).ok_or(DecodeError::Corrupt)?;
                let Some((level, time, body)) = self.body(cursor) else { return Ok(None) };
                let time_stamp = DateTime::from_secs(time);
                let message = LogMessage { level, time: time_stamp, category: category.clone(), body };
                Ok(Some(Step::Message(DecodedMessage { message, filter: *filter }, time)))
            }
        }
    }

    fn body(&self, cursor: &mut Cursor<'_>) -> Option<(Level, i64, String)> {
        let field = cursor.u8()?;
        let level = match field {
            FATAL => Level::Fatal,
            _ => [Level::Debug, Level::Info, Level::Warning, Level::Critical][usize::from(field & 3)],
        };
        let time = match field >> 3 {
            _ if field == FATAL => i64::from_le_bytes(cursor.array()?),
            TIME_EPOCH => i64::from_le_bytes(cursor.array()?),
            TIME_DELTA => self.last_time.saturating_add(cursor.varint()?.into()),
            delta => self.last_time.saturating_add(delta.into()),
        };
        Some((level, time, cursor.string()?))
    }
}

fn category(cursor: &mut Cursor<'_>) -> Option<Step> {
    let name = cursor.string()?;
    Some(Step::Category(name, CategoryFilter::from_bits(cursor.u8()?)))
}

fn recent(cursor: &mut Cursor<'_>, op: u32) -> Option<(u8, u32)> {
    let first = cursor.u8()?;
    if op == RECENT_MESSAGE_SHORT {
        return Some((first & 0xf, (first >> 4).into()));
    }
    Some((first, cursor.varint()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(secs: i64, level: Level, category: &str, body: &str) -> LogMessage {
        LogMessage { level, time: DateTime::from_secs(secs), category: category.into(), body: body.into() }
    }

    fn samples() -> Vec<LogMessage> {
        let start = 1_766_750_000;
        let mut messages = vec![
            message(start, Level::Info, "default", "first"),
            message(start + 1, Level::Debug, "qml", "tick"),
            message(start + 2, Level::Debug, "qml", "tick"),
            message(start + 50, Level::Debug, "qml", "tick"),
            message(start + 78, Level::Warning, "qml", "28 seconds"),
            message(start + 107, Level::Warning, "qml", "29 seconds"),
            message(start + 1000, Level::Critical, "qml", &"long ".repeat(100)),
            message(start + 1000 + 0xffff, Level::Info, "qml", "at the limit"),
            message(start + 200_000, Level::Info, "qml", "days later"),
            message(start + 200_001, Level::Fatal, "qml", "the end"),
            message(start + 200_002, Level::Info, "qml", &"x".repeat(70_000)),
        ];
        messages.extend((0..300).map(|i| message(start + 200_003, Level::Info, "many", &format!("message {i}"))));
        messages.push(message(start + 200_003, Level::Info, "many", "message 60"));
        messages.push(message(start + 200_003, Level::Info, "many", "message 1"));
        messages
    }

    fn encode(messages: &[LogMessage]) -> Vec<u8> {
        let mut writer = EncodedLogWriter::default();
        let mut out = EncodedLogWriter::header().to_vec();
        messages.iter().for_each(|m| writer.write(&mut out, m, CategoryFilter::from_level(Level::Info)));
        out
    }

    #[test]
    fn messages_round_trip_in_pieces() {
        let messages = samples();
        let data = encode(&messages);
        for piece in [1, 7, data.len()] {
            let mut reader = EncodedLogReader::default();
            let mut read = Vec::new();
            for chunk in data.chunks(piece) {
                reader.push(chunk);
                while let Some(decoded) = reader.read_message().unwrap() {
                    assert_eq!(decoded.filter, CategoryFilter::from_level(Level::Info));
                    read.push(decoded.message);
                }
            }
            assert_eq!(read, messages);
            assert!(read.iter().zip(&messages).all(|(a, b)| a.time == b.time));
            assert!(reader.remaining().is_empty());
        }
    }

    #[test]
    fn a_clock_set_back_keeps_the_last_time() {
        let messages = [message(1000, Level::Info, "a", "x"), message(10, Level::Info, "a", "y")];
        let mut reader = EncodedLogReader::default();
        reader.push(&encode(&messages));
        reader.read_message().unwrap();
        assert_eq!(reader.read_message().unwrap().unwrap().message.time.secs(), 1000);
    }

    #[test]
    fn bad_data_is_an_error() {
        let mut reader = EncodedLogReader::default();
        reader.push(&[9]);
        assert_eq!(reader.read_message().unwrap_err(), DecodeError::Version(9));

        for data in [[LOG_VERSION, 7, 0, 0], [LOG_VERSION, 1, 3, 0]] {
            let mut reader = EncodedLogReader::default();
            reader.push(&data);
            assert_eq!(reader.read_message().unwrap_err(), DecodeError::Corrupt);
        }
    }

    #[test]
    fn noise_never_panics() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        for _ in 0..2000 {
            let mut data = vec![LOG_VERSION];
            for _ in 0..64 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                data.push(if seed & 3 == 0 { (seed >> 8) as u8 & 7 } else { (seed >> 8) as u8 });
            }
            let mut reader = EncodedLogReader::default();
            reader.push(&data);
            while let Ok(Some(decoded)) = reader.read_message() {
                _ = decoded.message.time.format_ms();
            }
        }
    }
}
