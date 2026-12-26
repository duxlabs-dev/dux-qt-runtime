//! The logger: which messages show, and where they go.
//!
//! Ported from src/core/logging.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use super::encoded::EncodedLogWriter;
use super::{BARE, Category, CategoryFilter, DEFAULT, Level, LogMessage, Rule, Style, parse_rules, write_line};
use crate::env::Env;
use crate::filelock::{self, LockResult};
use crate::log;
use crate::qt::path::to_string;
use crate::qt::text::quote;
use crate::qt::time::DateTime;
use crate::service::lock;

pub(super) const LOGGING: Category = Category::new("quickshell.logging", Level::Warning);
/// Qt says this for every overridden property.
const PROPERTY_CACHE: &str = "qt.qml.propertyCache.append";

pub struct LogConfig {
    pub color: bool,
    pub timestamp: bool,
    /// Drop what is not shown instead of keeping it in the encoded log.
    pub sparse: bool,
    pub default_level: Level,
    pub rules: String,
    pub prefix: String,
    /// Where messages are printed.
    pub output: Box<dyn Write + Send>,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            color: true,
            timestamp: false,
            sparse: false,
            default_level: Level::Warning,
            rules: String::new(),
            prefix: String::new(),
            output: Box::new(io::stdout()),
        }
    }
}

/// Takes the messages of the whole runtime. Clones log to the same place, and the default one nowhere.
#[derive(Clone, Default)]
pub struct Logger(Option<Arc<Inner>>);

struct Inner {
    color: bool,
    timestamp: bool,
    sparse: bool,
    default_level: Level,
    rules_text: String,
    prefix: String,
    rules: Vec<Rule>,
    filter_property_cache: bool,
    categories: Mutex<HashMap<String, Filters>>,
    output: Mutex<Box<dyn Write + Send>>,
    /// Kept in memory until the files exist.
    files: Mutex<LogFiles>,
}

#[derive(Clone, Copy)]
struct Filters {
    /// What is logged at all.
    logged: CategoryFilter,
    /// What is printed.
    shown: CategoryFilter,
}

struct Record {
    message: LogMessage,
    filters: Filters,
}

impl Logger {
    pub fn new(env: &Env, config: LogConfig) -> Self {
        // Qt's own filter is not used for quickshell categories: some systems ship a configuration that hides
        // everything. The variable still counts.
        let (mut rules, mut malformed) = parse_rules(env.get("QT_LOGGING_RULES").unwrap_or(""));
        let (more_rules, more_malformed) = parse_rules(&config.rules);
        rules.extend(more_rules);
        malformed.extend(more_malformed);

        let logger = Self(Some(Arc::new(Inner {
            color: config.color,
            timestamp: config.timestamp,
            sparse: config.sparse,
            default_level: config.default_level,
            rules_text: config.rules,
            prefix: config.prefix,
            rules,
            filter_property_cache: !env.is_set("QS_NO_FILTER_QT_LOGS"),
            categories: Mutex::default(),
            output: Mutex::new(config.output),
            files: Mutex::new(LogFiles::early()),
        })));
        for rule in malformed {
            log!(logger, LOGGING, Warning, "Ignoring malformed logging rule: '{rule}'");
        }
        log!(logger, LOGGING, Debug, "Logger initialized.");
        logger
    }

    pub fn color(&self) -> bool {
        self.0.as_ref().is_some_and(|i| i.color)
    }

    pub fn timestamp(&self) -> bool {
        self.0.as_ref().is_some_and(|i| i.timestamp)
    }

    pub fn is_sparse(&self) -> bool {
        self.0.as_ref().is_some_and(|i| i.sparse)
    }

    pub fn default_level(&self) -> Level {
        self.0.as_ref().map_or(Level::Warning, |i| i.default_level)
    }

    pub fn rules(&self) -> &str {
        self.0.as_ref().map_or("", |i| &i.rules_text)
    }

    /// Whether a message would go anywhere, so an expensive one need not be built.
    pub fn enabled(&self, category: &Category, level: Level) -> bool {
        self.dynamic_enabled(category.name, category.default_level, level)
    }

    /// As [`Self::enabled`], for a category named at run time.
    pub fn dynamic_enabled(&self, category: &str, default_level: Level, level: Level) -> bool {
        self.0.as_ref().is_some_and(|i| i.filters(category, default_level).logged.shows(level))
    }

    pub fn log(&self, category: &Category, level: Level, body: impl Into<String>) {
        self.log_dynamic(category.name, category.default_level, level, body.into());
    }

    /// Logs to a category named at run time, such as one made in QML.
    pub fn log_dynamic(&self, category: &str, default_level: Level, level: Level, body: String) {
        let Some(inner) = &self.0 else { return };
        let filters = inner.filters(category, default_level);
        if !filters.logged.shows(level) {
            return;
        }
        let message = LogMessage { level, time: DateTime::now(), category: category.to_owned(), body };
        if filters.shown.shows(level) {
            let style = Style { color: inner.color, timestamp: inner.timestamp, prefix: &inner.prefix };
            let mut output = lock(&inner.output);
            // There is nowhere left to report a closed terminal to.
            _ = write_line(&mut **output, &message, style).and_then(|()| output.flush());
        }

        let record = Record { message, filters };
        // Written here and not elsewhere: the files are in a directory of the system's memory, and nothing is lost if
        // the process ends.
        let ended = lock(&inner.files).write(&record);
        self.report_ended(ended);
    }

    fn report_ended(&self, ended: Option<io::Error>) {
        if ended.is_some() {
            log!(self, LOGGING, Critical, "Detailed logger failed to write. Ending detailed logs.");
        }
    }

    /// Prints a line as it is: the output of a command.
    pub fn bare(&self, level: Level, body: impl Into<String>) {
        self.log(&BARE, level, body);
    }

    /// Keeps nothing, as there will be no files.
    pub fn end_files(&self) {
        if let Some(inner) = &self.0 {
            *lock(&inner.files) = LogFiles::default();
        }
    }

    /// Moves the log to files in the instance's directory.
    pub fn init_files(&self, run_dir: &Path) {
        let Some(inner) = &self.0 else { return };
        log!(self, LOGGING, Debug, "Starting filesystem logging...");
        let path = run_dir.join("log.log");
        let detailed_path = run_dir.join("log.qslog");
        let open = |path: &Path| OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path);

        let plain = open(&path);
        let detailed = open(&detailed_path);
        let [name, detailed_name] = [&path, &detailed_path].map(|p| quote(&to_string(p)));
        match &plain {
            Ok(_) => log!(self, DEFAULT, Info, "Saving logs to {detailed_name}"),
            Err(_) => log!(
                self,
                LOGGING,
                Critical,
                "Could not start filesystem logger as the log file could not be created: {name}"
            ),
        }
        match &detailed {
            Ok(file) => {
                if !matches!(filelock::try_lock(file), Ok(LockResult::Acquired)) {
                    log!(
                        self,
                        LOGGING,
                        Warning,
                        "Unable to set lock marker on detailed log file. --follow from other instances will not work."
                    );
                }
                log!(self, LOGGING, Info, "Saving detailed logs to {name}");
            }
            Err(_) => log!(
                self,
                LOGGING,
                Critical,
                "Could not start detailed filesystem logger as the log file could not be created: {detailed_name}"
            ),
        }

        // Nothing may be logged while the files are locked.
        let failed = lock(&inner.files).move_to(plain.ok(), detailed.ok());
        if let Err(error) = failed {
            log!(self, LOGGING, Critical, "Failed to copy log to its file: {error}");
        }
        log!(self, LOGGING, Debug, "Switched logging to disk logs.");
    }
}

impl Inner {
    fn filters(&self, category: &str, default_level: Level) -> Filters {
        let mut categories = lock(&self.categories);
        if let Some(filters) = categories.get(category) {
            return *filters;
        }
        let filters = self.new_filters(category, default_level);
        categories.insert(category.to_owned(), filters);
        filters
    }

    fn new_filters(&self, category: &str, default_level: Level) -> Filters {
        let own = category.starts_with("quickshell.");
        let mut shown = CategoryFilter::from_level(default_level);
        if own {
            shown = shown.union(CategoryFilter::from_level(self.default_level));
        } else {
            // Qt hides the debug messages of its own categories unless a rule asks for them.
            shown.debug &= category != "qt" && !category.starts_with("qt.");
            shown.warning &= !(self.filter_property_cache && category == PROPERTY_CACHE);
        }
        shown.apply(category, &self.rules);
        let logged = if own && !self.sparse { CategoryFilter::default() } else { shown };
        Filters { logged, shown }
    }
}

enum Out {
    File(File),
    Memory(Vec<u8>),
}

impl Out {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        match self {
            Self::File(file) => file.write_all(data),
            Self::Memory(memory) => {
                memory.extend(data);
                Ok(())
            }
        }
    }

    fn into_memory(self) -> Vec<u8> {
        match self {
            Self::File(_) => Vec::new(),
            Self::Memory(memory) => memory,
        }
    }
}

#[derive(Default)]
struct LogFiles {
    plain: Option<Out>,
    detailed: Option<(Out, EncodedLogWriter)>,
    buffer: Vec<u8>,
}

impl LogFiles {
    fn early() -> Self {
        let mut detailed = Out::Memory(Vec::new());
        let written = detailed.write(&EncodedLogWriter::header()).is_ok();
        Self {
            plain: Some(Out::Memory(Vec::new())),
            detailed: written.then(|| (detailed, EncodedLogWriter::default())),
            buffer: Vec::new(),
        }
    }

    /// The error that ended the encoded log, once.
    fn write(&mut self, record: &Record) -> Option<io::Error> {
        self.buffer.clear();
        let style = Style { color: false, timestamp: true, prefix: "" };
        if let Some(plain) = self.plain.as_mut().filter(|_| record.filters.shown.shows(record.message.level)) {
            _ = write_line(&mut self.buffer, &record.message, style);
            _ = plain.write(&self.buffer);
            self.buffer.clear();
        }

        let (out, writer) = self.detailed.as_mut()?;
        writer.write(&mut self.buffer, &record.message, record.filters.shown);
        // In one write, so that a follower sees whole messages.
        let error = out.write(&self.buffer).err()?;
        self.detailed = None;
        Some(error)
    }

    fn move_to(&mut self, plain: Option<File>, detailed: Option<File>) -> io::Result<()> {
        let mut result = Ok(());
        // One without a file ends, as it would fill the memory.
        let old = std::mem::take(self);
        if let Some(file) = plain {
            let mut file = Out::File(file);
            result = file.write(&old.plain.map(Out::into_memory).unwrap_or_default());
            self.plain = Some(file);
        }
        if let Some(file) = detailed {
            let mut file = Out::File(file);
            let old = old.detailed.map(|(old, writer)| (old.into_memory(), writer));
            let (data, writer) =
                old.unwrap_or_else(|| (EncodedLogWriter::header().to_vec(), EncodedLogWriter::default()));
            match file.write(&data) {
                Ok(()) => self.detailed = Some((file, writer)),
                Err(error) => result = result.and(Err(error)),
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_kept_without_files() {
        let logger = || Logger::new(&Env::default(), LogConfig { output: Box::new(io::sink()), ..Default::default() });
        let (failed, ended) = (logger(), logger());
        failed.init_files(Path::new("/nowhere"));
        ended.end_files();
        for logger in [failed, ended] {
            let files = lock(&logger.0.as_ref().unwrap().files);
            assert!(files.plain.is_none() && files.detailed.is_none());
        }
    }
}
