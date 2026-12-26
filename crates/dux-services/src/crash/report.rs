//! Writes down what is known of a crash.
//!
//! Ported from src/crash/main.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::fmt::Write;
use std::path::Path;

use super::REPORTER;
use super::snapshot::Snapshot;
use super::trace::stacktrace;
use crate::cli::Program;
use crate::instance::InstanceInfo;
use crate::log;
use crate::log::encoded::EncodedLogReader;
use crate::log::ring::RingBuffer;
use crate::log::{Logger, Style};
use crate::paths::RuntimeDir;
use crate::qt::path::to_string;
use crate::qt::text::quote;

/// The end of the log that goes into the report: this many lines, of this many seconds.
const LINES: usize = 100;
const SECONDS: i64 = 10;

pub(super) fn write(
    dir: &Path,
    instance: &InstanceInfo,
    (snapshot, stack, maps): (&Snapshot, &[u8], &str),
    program: &Program,
    logger: &Logger,
) {
    let name = quote(&to_string(dir));
    log!(logger, REPORTER, Debug, "Recording crash information at {name}");
    if let Err(error) = std::fs::create_dir_all(dir) {
        log!(logger, REPORTER, Critical, "Failed to create folder {name} to save crash information: {error}");
        return;
    }

    let encoded = RuntimeDir::open(&program.env, logger)
        .and_then(|runtime| std::fs::read(runtime.instance(&instance.instance_id).join("log.qslog")).ok());
    if let Some(encoded) = &encoded
        && let Err(error) = std::fs::write(dir.join("log.qslog.log"), encoded)
    {
        log!(logger, REPORTER, Critical, "Failed to save log: {error}");
    }

    let mut report = program.build.combined(&program.env);
    let Snapshot { signal, address, core, .. } = snapshot;
    let InstanceInfo { instance_id, shell_id, config_path, .. } = instance;
    _ = write!(
        report,
        "\n===== Instance Information =====\nSignal: {} ({signal})\n{}\
         Crashed process ID: {core}\nRun ID: {instance_id}\nShell ID: {shell_id}\nConfig Path: {config_path}\n\
         \n===== Stacktrace =====\n",
        describe(*signal),
        address.map(|address| format!("Address: 0x{address:x}\n")).unwrap_or_default()
    );
    let trace = stacktrace(snapshot, stack, maps);
    report += if trace.is_empty() { "(no trace available)\n" } else { &trace };
    report += "\n===== Log Tail =====\n";
    report += &encoded.map_or_else(|| "(failed to open log)\n".to_owned(), |log| recent_logs(&log));

    match std::fs::write(dir.join("report.txt"), report) {
        Ok(()) => log!(logger, REPORTER, Debug, "Recorded crash information."),
        Err(error) => log!(logger, REPORTER, Critical, "Failed to write the crash report: {error}"),
    }
}

/// As `strsignal` puts it.
fn describe(signal: u64) -> &'static str {
    match signal as i32 {
        libc::SIGSEGV => "Segmentation fault",
        libc::SIGABRT => "Aborted",
        libc::SIGFPE => "Floating point exception",
        libc::SIGILL => "Illegal instruction",
        libc::SIGBUS => "Bus error",
        libc::SIGTRAP => "Trace/breakpoint trap",
        _ => "Unknown signal",
    }
}

fn recent_logs(encoded: &[u8]) -> String {
    let mut reader = EncodedLogReader::default();
    reader.push(encoded);
    let mut tail = RingBuffer::new(LINES);
    // It may end within a message.
    while let Ok(Some(decoded)) = reader.read_message() {
        tail.push(decoded.message);
    }
    if !reader.has_header() {
        return "(failed to read log header)\n".to_owned();
    }
    let Some(newest) = tail.get(0).map(|message| message.time) else { return "(no logs)\n".to_owned() };
    let style = Style { color: false, timestamp: true, prefix: "" };
    let recent = tail.drain_oldest().filter(|message| message.time.secs_to(newest) <= SECONDS);
    recent.map(|message| format!("{}\n", message.format(style))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::encoded::EncodedLogWriter;
    use crate::log::{CategoryFilter, Level, LogMessage};
    use crate::qt::time::DateTime;

    fn encoded(messages: &[(i64, String)]) -> Vec<u8> {
        let mut log = EncodedLogWriter::header().to_vec();
        let mut writer = EncodedLogWriter::default();
        for (time, body) in messages {
            let time = DateTime::from_secs(*time);
            let message = LogMessage { level: Level::Info, time, category: "default".into(), body: body.clone() };
            writer.write(&mut log, &message, CategoryFilter::default());
        }
        log
    }

    #[test]
    fn the_log_ends_with_the_crash() {
        assert_eq!(recent_logs(&[]), "(failed to read log header)\n");
        assert_eq!(recent_logs(&encoded(&[])), "(no logs)\n");
        let mut messages = vec![(1000, "old".into())];
        messages.extend((0..120).map(|i| (1011, format!("line {i}"))));
        let log = encoded(&messages);
        let text = recent_logs(&log);
        assert_eq!(text.lines().count(), LINES);
        assert!(text.lines().next().unwrap().ends_with("line 20") && text.ends_with("line 119\n"), "{text}");
        assert_eq!(recent_logs(&log[..log.len() - 3]).lines().count(), LINES);

        let log = encoded(&[(1000, "old".into()), (1001, "ten seconds".into()), (1011, "new".into())]);
        let text = recent_logs(&log);
        assert!(!text.contains("old") && text.contains("ten seconds") && text.contains("new"), "{text}");
    }
}
