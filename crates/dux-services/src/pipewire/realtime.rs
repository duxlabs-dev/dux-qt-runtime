//! Asks RealtimeKit to let a thread run before others, so that it doesn't keep the graph waiting.

use std::time::Duration;

use rune_dbus::{Connection, Error, Value};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

use super::LOOP;
use crate::dbus::SYSTEM_ADDRESS;
use crate::env::Env;
use crate::log;
use crate::log::Logger;

const NAME: &str = "org.freedesktop.RealtimeKit1";
const PATH: &str = "/org/freedesktop/RealtimeKit1";
const TIMEOUT: Duration = Duration::from_secs(5);

fn ask(address: &str, thread: i32) -> Result<(), Error> {
    let connection = Connection::connect_address(address, TIMEOUT)?;
    let property = |name: &str| -> Result<Option<u64>, Error> {
        let get = ("org.freedesktop.DBus.Properties", "Get");
        let value: Value = connection.call(Some(NAME), PATH, Some(get.0), get.1, &(NAME, name), TIMEOUT)?;
        Ok(match value {
            Value::I32(number) => u64::try_from(number).ok(),
            Value::I64(number) => u64::try_from(number).ok(),
            _ => None,
        })
    };
    // Which it insists on: a thread that never waits is ended by the kernel after this time in microseconds.
    let longest = property("RTTimeUSecMax")?.unwrap_or(200_000);
    let limit = getrlimit(Resource::Rttime);
    if limit.maximum.is_none_or(|maximum| maximum > longest) {
        let limit = Rlimit { current: Some(limit.current.unwrap_or(longest).min(longest)), maximum: Some(longest) };
        setrlimit(Resource::Rttime, limit).map_err(|error| Error::Io(error.into()))?;
    }
    let priority = property("MaxRealtimePriority")?.unwrap_or(20).min(20);
    let ids = (u64::from(std::process::id()), u64::try_from(thread).unwrap_or_default());
    let body = (ids.0, ids.1, u32::try_from(priority).unwrap_or(1));
    connection.call(Some(NAME), PATH, Some(NAME), "MakeThreadRealtimeWithPID", &body, TIMEOUT)
}

/// Does nothing if there is no RealtimeKit.
pub fn request(env: &Env, logger: &Logger, thread: i32) {
    let address = env.non_empty("DBUS_SYSTEM_BUS_ADDRESS").unwrap_or(SYSTEM_ADDRESS).to_owned();
    let logger = logger.clone();
    let ask = move || {
        if let Err(error) = ask(&address, thread) {
            log!(logger, LOOP, Info, "The thread for peaks has no realtime priority: {error}");
        }
    };
    _ = std::thread::Builder::new().name("realtime".into()).spawn(ask);
}
