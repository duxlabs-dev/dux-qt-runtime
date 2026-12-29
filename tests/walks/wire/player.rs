// SPDX-License-Identifier: LGPL-3.0-only
//! A private, silent MPRIS clock. The walk advances it once.
use rune_dbus::{CallContext, Connection, Decoder, EncodedBody, Interface, MethodError, Value, VarDict};
use std::{
    path::Path,
    sync::atomic::{AtomicI64, Ordering},
    time::Duration,
};
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";
static POSITION: AtomicI64 = AtomicI64::new(0);
struct Service(&'static str);
impl Interface for Service {
    fn name(&self) -> &'static str {
        self.0
    }
    fn call(&self, _: &CallContext<'_>, member: &str, _: &mut Decoder<'_>) -> Result<EncodedBody, MethodError> {
        Err(MethodError::unknown_method(member))
    }
    fn get_property(&self, key: &str) -> Option<Result<Value, MethodError>> {
        let mut all = VarDict::new();
        self.get_all_properties(&mut all);
        all.remove(key).map(Ok)
    }
    fn get_all_properties(&self, out: &mut VarDict) {
        if self.0 == ROOT {
            out.insert("Identity".into(), "Walk".into());
            return;
        }
        let meta = VarDict::from([
            ("xesam:title".into(), "Tick".into()),
            ("mpris:length".into(), 120_000_000i64.into()),
            ("xesam:artist".into(), vec!["Walk".to_string()].into()),
        ]);
        for (k, v) in [
            ("PlaybackStatus", "Playing".into()),
            ("Metadata", meta.into()),
            ("CanControl", true.into()),
            ("CanPlay", true.into()),
            ("Rate", 1.0.into()),
            ("Position", POSITION.load(Ordering::Relaxed).into()),
        ] {
            out.insert(k.into(), v);
        }
    }
}
fn main() {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap();
    assert_eq!(std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap(), format!("unix:path={dir}/bus"));
    let c = Connection::session().unwrap();
    c.serve_at(PATH, Service(ROOT));
    c.serve_at(PATH, Service(PLAYER));
    c.request_name("org.mpris.MediaPlayer2.walk", 0, Duration::from_secs(2)).unwrap();
    loop {
        c.pump_incoming().unwrap();
        if Path::new("tick").exists() && POSITION.swap(1_000_000, Ordering::Relaxed) == 0 {
            c.emit_properties_changed(PATH, PLAYER, VarDict::from([("Position".into(), 1_000_000i64.into())]), &[])
                .unwrap();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
