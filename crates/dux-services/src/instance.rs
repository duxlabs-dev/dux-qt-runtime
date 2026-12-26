//! What an instance tells about itself in its lock file.
//!
//! Ported from src/core/instanceinfo.cpp of dux-qt-runtime (LGPL-3.0-only).

use crate::log::Level;
use crate::qt::datastream::{Reader, Result, Wire, wire_struct};
use crate::qt::time::DateTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstanceInfo {
    pub instance_id: String,
    pub config_path: String,
    pub shell_id: String,
    pub app_id: String,
    pub launch_time: DateTime,
    pub pid: i32,
    pub display: String,
}

impl Default for InstanceInfo {
    fn default() -> Self {
        Self {
            instance_id: String::new(),
            config_path: String::new(),
            shell_id: String::new(),
            app_id: String::new(),
            launch_time: DateTime::default(),
            pid: -1,
            display: String::new(),
        }
    }
}

wire_struct!(InstanceInfo { instance_id, config_path, shell_id, app_id, launch_time, pid, display });

/// An instance found through its lock file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstanceLockInfo {
    /// The process holding the lock, or nothing once it is gone.
    pub pid: Option<i32>,
    pub instance: InstanceInfo,
}

impl InstanceLockInfo {
    pub fn is_dead(&self) -> bool {
        self.pid.is_none()
    }
}

/// What a crashed instance passes on to the one that replaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelaunchInfo {
    pub instance: InstanceInfo,
    pub no_color: bool,
    pub timestamp: bool,
    pub sparse_logs_only: bool,
    pub default_log_level: Level,
    pub log_rules: String,
}

wire_struct!(RelaunchInfo { instance, no_color, timestamp, sparse_logs_only, default_log_level, log_rules });

impl Wire for Level {
    fn write(&self, out: &mut Vec<u8>) {
        (*self as u32).write(out);
    }

    fn read(input: &mut Reader<'_>) -> Result<Self> {
        Ok(match input.get::<u32>()? {
            0 => Self::Debug,
            2 => Self::Critical,
            3 => Self::Fatal,
            4 => Self::Info,
            _ => Self::Warning,
        })
    }
}

/// The id of an instance: its process id and launch time in base 36.
pub fn instance_id(pid: u32, launch_time: DateTime) -> String {
    base36(pid.into()) + &base36(launch_time.secs().max(0) as u64)
}

/// Least significant digit first, so ids of instances launched together differ early.
fn base36(mut number: u64) -> String {
    let mut out = String::new();
    loop {
        out.push(char::from(b"0123456789abcdefghijklmnopqrstuvwxyz"[(number % 36) as usize]));
        number /= 36;
        if number == 0 {
            return out;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_have_the_lowest_digit_first() {
        assert_eq!(base36(0), "0");
        assert_eq!(base36(36), "01");
        assert_eq!(base36(35), "z");
        assert_eq!(instance_id(37, DateTime::from_secs(36)), "1101");
    }
}
