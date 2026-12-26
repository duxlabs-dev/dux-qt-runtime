//! Prints encoded logs, and keeps printing while they are written.
//!
//! Ported from src/core/logging.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::mpsc;

use super::encoded::{DecodeError, EncodedLogReader, LOG_VERSION};
use super::ring::RingBuffer;
use super::{CategoryFilter, DEFAULT, Logger, Rule, Style, parse_rules, write_line};
use crate::filelock;
use crate::io::{Interest, Io};
use crate::log;

#[derive(Clone, Debug, Default)]
pub struct ReadOptions {
    pub color: bool,
    pub timestamps: bool,
    /// Print only this many messages from the end. All of them at 0.
    pub tail: usize,
    /// Keep reading until the process that writes the log ends.
    pub follow: bool,
    /// Rules on top of the filters the log was written with.
    pub rules: String,
}

struct LogReader<'a> {
    file: File,
    decoder: EncodedLogReader,
    filters: HashMap<String, CategoryFilter>,
    rules: Vec<Rule>,
    options: &'a ReadOptions,
    tail: usize,
    logger: &'a Logger,
}

/// Prints a log. False if it could not be read to its end, which the logger is told about.
pub fn read_encoded_logs(path: &Path, options: &ReadOptions, out: &mut dyn Write, logger: &Logger) -> bool {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(_) => {
            let path = crate::qt::text::quote(&crate::qt::path::to_string(path));
            log!(logger, super::BARE, Critical, "Failed to open log file {path}");
            return false;
        }
    };

    let mut reader = LogReader {
        file,
        decoder: EncodedLogReader::default(),
        filters: HashMap::new(),
        rules: logger.parse_rules(&options.rules),
        options,
        tail: options.tail,
        logger,
    };
    if !options.follow {
        return reader.read(out) && reader.finish();
    }
    reader.follow(path, out)
}

impl LogReader<'_> {
    /// Prints what was written since the last call.
    fn read(&mut self, out: &mut dyn Write) -> bool {
        self.try_read(out).unwrap_or_else(|error| {
            // Whoever read the output is gone, which is no error of the log.
            if error.kind() != io::ErrorKind::BrokenPipe {
                log!(self.logger, DEFAULT, Critical, "Failed to read log: {error}");
            }
            false
        })
    }

    fn try_read(&mut self, out: &mut dyn Write) -> io::Result<bool> {
        let style = Style { color: self.options.color, timestamp: self.options.timestamps, prefix: "" };
        let mut tail = RingBuffer::new(self.tail);
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let length = self.file.read(&mut buffer)?;
            if length == 0 {
                break;
            }
            self.decoder.push(&buffer[..length]);
            loop {
                let decoded = match self.decoder.read_message() {
                    Ok(Some(decoded)) => decoded,
                    Ok(None) => break,
                    Err(error) => return Ok(self.report(error)),
                };
                let message = decoded.message;
                let filter = *self.filters.entry(message.category.clone()).or_insert_with(|| {
                    let mut filter = decoded.filter;
                    filter.apply(&message.category, &self.rules);
                    filter
                });
                if !filter.shows(message.level) {
                    continue;
                }
                if self.tail == 0 { write_line(out, &message, style)? } else { tail.push(message) }
            }
        }
        // The limit is for what was there before, not for what is written while following.
        self.tail = 0;
        for message in tail.drain_oldest() {
            write_line(out, &message, style)?;
        }
        out.flush()?;
        Ok(true)
    }

    fn report(&self, error: DecodeError) -> bool {
        match error {
            DecodeError::Version(version) => log!(
                self.logger,
                DEFAULT,
                Critical,
                "This log was encoded with version {version} of the quickshell log encoder, which cannot be decoded \
                 by the current version of quickshell, with log version {LOG_VERSION}"
            ),
            DecodeError::Corrupt => self.report_remaining(),
        }
        false
    }

    fn report_remaining(&self) {
        let remaining = self.decoder.remaining();
        let text: String = remaining.iter().take(256).map(|b| b.escape_ascii().to_string()).collect();
        log!(self.logger, DEFAULT, Critical, "An error occurred parsing the end of this log file.");
        log!(self.logger, DEFAULT, Critical, "Remaining data: \"{text}\"");
    }

    /// Checks that nothing is left once no more can be written.
    fn finish(&self) -> bool {
        if !self.decoder.has_header() {
            log!(self.logger, DEFAULT, Critical, "Failed to read log header.");
            return false;
        }
        if !self.decoder.remaining().is_empty() {
            self.report_remaining();
            return false;
        }
        true
    }

    fn follow(&mut self, path: &Path, out: &mut dyn Write) -> bool {
        enum Event {
            Changed,
            Closed,
        }
        let (sender, events) = mpsc::channel();

        // Watching starts before the first read, so nothing written in between is missed.
        let changed = sender.clone();
        let watch = Io::default().watch(path, Interest::Contents, move || _ = changed.send(Event::Changed));
        if let Err(error) = &watch {
            log!(self.logger, super::manager::LOGGING, Warning, "Failed to watch log file: {error}");
        }

        if !self.read(out) {
            return false;
        }

        match self.file.try_clone() {
            Ok(file) => {
                let logger = self.logger.clone();
                std::thread::spawn(move || {
                    if let Err(error) = filelock::wait_unlocked(&file) {
                        log!(
                            logger,
                            super::manager::LOGGING,
                            Warning,
                            "Failed to wait for write locks to be removed from log file with error code {}: {error}",
                            error.raw_os_error().unwrap_or(0)
                        );
                    }
                    _ = sender.send(Event::Closed);
                });
            }
            Err(error) => {
                log!(self.logger, super::manager::LOGGING, Critical, "Failed to follow log file: {error}");
                return false;
            }
        }

        for event in events {
            if !self.read(out) {
                return false;
            }
            if matches!(event, Event::Closed) {
                break;
            }
        }
        self.finish()
    }
}

impl Logger {
    /// Parses rules, warning about malformed ones.
    pub fn parse_rules(&self, text: &str) -> Vec<Rule> {
        let (rules, malformed) = parse_rules(text);
        for rule in malformed {
            log!(self, super::manager::LOGGING, Warning, "Ignoring malformed logging rule: '{rule}'");
        }
        rules
    }
}
