//! Log messages, their categories and filters, the terminal output and the log files.
//!
//! Ported from src/core/logging.cpp of dux-qt-runtime (LGPL-3.0-only).

pub mod encoded;
mod manager;
pub mod reader;
pub mod ring;
mod rules;

pub use manager::{LogConfig, Logger};
pub use reader::{ReadOptions, read_encoded_logs};
pub use rules::{CategoryFilter, Rule, parse_rules};

use std::fmt;
use std::io::{self, Write};

use crate::qt::time::DateTime;

/// The severity of a message, numbered as QtMsgType.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Level {
    Debug = 0,
    Warning = 1,
    Critical = 2,
    Fatal = 3,
    Info = 4,
}

/// A category and the lowest level it shows without rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Category {
    pub name: &'static str,
    pub default_level: Level,
}

impl Category {
    pub const fn new(name: &'static str, default_level: Level) -> Self {
        Self { name, default_level }
    }
}

/// Messages without a category.
pub const DEFAULT: Category = Category::new("default", Level::Debug);
/// Messages printed as they are, without level or category: the output of the command line.
pub const BARE: Category = Category::new("quickshell.bare", Level::Debug);

#[derive(Clone, Debug)]
pub struct LogMessage {
    pub level: Level,
    pub time: DateTime,
    pub category: String,
    pub body: String,
}

/// Compares everything but the time.
impl PartialEq for LogMessage {
    fn eq(&self, other: &Self) -> bool {
        self.level == other.level && self.category == other.category && self.body == other.body
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Style<'a> {
    pub color: bool,
    pub timestamp: bool,
    pub prefix: &'a str,
}

impl LogMessage {
    pub fn format(&self, style: Style<'_>) -> impl fmt::Display {
        fmt::from_fn(move |f| self.fmt(style, f))
    }

    fn fmt(&self, style: Style<'_>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let color = |code: &'static str| if style.color { code } else { "" };
        const GRAY: &str = "\x1b[90m";
        const RESET: &str = "\x1b[0m";

        if !style.prefix.is_empty() {
            let space = if style.timestamp { " " } else { "" };
            write!(f, "{}[{}]{space}{}", color(GRAY), style.prefix, color(RESET))?;
        }
        if style.timestamp {
            write!(f, "{}{}", color(GRAY), self.time.format_ms())?;
        }
        if self.category == BARE.name {
            let space = if style.prefix.is_empty() { "" } else { " " };
            return write!(f, "{space}{}", self.body);
        }

        let (code, name) = match self.level {
            Level::Debug => ("\x1b[34m", " DEBUG"),
            Level::Info => ("\x1b[32m", "  INFO"),
            Level::Warning => ("\x1b[33m", "  WARN"),
            Level::Critical => ("\x1b[31m", " ERROR"),
            Level::Fatal => ("\x1b[31m", " FATAL"),
        };
        write!(f, "{}{name}", color(code))?;

        // A fatal message stays red to its end.
        let fatal = self.level == Level::Fatal;
        if self.category != DEFAULT.name {
            write!(f, "{} {}", if fatal { "" } else { color("\x1b[97m") }, self.category)?;
        }
        let (before, after) = if fatal { ("", color(RESET)) } else { (color(RESET), "") };
        write!(f, "{before}: {}{after}", self.body)
    }
}

pub(crate) fn write_line(out: &mut dyn Write, message: &LogMessage, style: Style<'_>) -> io::Result<()> {
    out.write_all(format!("{}\n", message.format(style)).as_bytes())
}

/// Logs a formatted message, formatting it only when its category is enabled.
#[macro_export]
macro_rules! log {
    ($logger:expr, $category:expr, $level:ident, $($arg:tt)+) => {{
        let logger: &$crate::log::Logger = &$logger;
        if logger.enabled(&$category, $crate::log::Level::$level) {
            logger.log(&$category, $crate::log::Level::$level, format!($($arg)+));
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(level: Level, category: &str) -> LogMessage {
        LogMessage { level, time: DateTime(0), category: category.into(), body: "text".into() }
    }

    #[test]
    fn plain_lines() {
        let style = Style::default();
        assert_eq!(message(Level::Info, "default").format(style).to_string(), "  INFO: text");
        assert_eq!(message(Level::Warning, "qml").format(style).to_string(), "  WARN qml: text");
        assert_eq!(message(Level::Critical, "a.b").format(style).to_string(), " ERROR a.b: text");
        assert_eq!(message(Level::Info, "quickshell.bare").format(style).to_string(), "text");
    }

    #[test]
    fn coloured_lines() {
        let style = Style { color: true, ..Default::default() };
        assert_eq!(message(Level::Info, "default").format(style).to_string(), "\x1b[32m  INFO\x1b[0m: text");
        assert_eq!(message(Level::Debug, "qml").format(style).to_string(), "\x1b[34m DEBUG\x1b[97m qml\x1b[0m: text");
        assert_eq!(message(Level::Fatal, "qml").format(style).to_string(), "\x1b[31m FATAL qml: text\x1b[0m");
    }

    #[test]
    fn prefixed_lines() {
        let style = Style { prefix: "READER", ..Default::default() };
        assert_eq!(message(Level::Info, "quickshell.bare").format(style).to_string(), "[READER] text");
        assert_eq!(message(Level::Info, "default").format(style).to_string(), "[READER]  INFO: text");
    }
}
