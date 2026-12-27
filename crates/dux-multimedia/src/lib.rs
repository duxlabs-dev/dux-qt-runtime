//! QtMultimedia. Only the platform modules handle native media objects.
use dux_engine::{Engine, Error, Native, Obj, SigId, Slot, Value, WeakObj, class};
use dux_scene::Pixels;
use platform::Picture;
use session::{Command, Event, Session};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};
mod audio;
mod effect;
mod metadata;
mod movie;
mod output;
mod player;
mod session;
mod video;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
#[path = "unsupported.rs"]
mod platform;

pub fn register(e: &Engine) {
    e.register(
        "QtMultimedia",
        &["QtQuick"],
        &[
            ("MediaPlayer", &player::PLAYER),
            ("AudioOutput", &output::AUDIO),
            ("MediaDevices", &output::DEVICES),
            ("VideoOutput", &video::OUTPUT),
            ("Video", &movie::MOVIE),
            ("SoundEffect", &effect::EFFECT),
            ("MediaMetaData", &metadata::META),
        ],
    )
}
/// For a program to call first. Whether it was started only to help another one with its videos, and
/// is done.
pub fn helped() -> bool {
    #[cfg(target_os = "linux")]
    return platform::helped();
    #[cfg(not(target_os = "linux"))]
    false
}
/// Begins what the first video would wait for, in programs that import QtMultimedia.
pub fn get_ready(_e: &Engine) {
    #[cfg(target_os = "linux")]
    if _e.is_imported("QtMultimedia") {
        platform::get_ready()
    }
}
fn first(a: &[Value]) -> Value {
    a.first().cloned().unwrap_or_default()
}
fn resolved(o: &Obj, slot: Slot) -> String {
    dux_quick::image::resolve(o, &o.string(slot))
}
fn dispatch(o: &Obj, e: Event) {
    if o.is_class(&effect::EFFECT) { effect::dispatch(o, e) } else { player::dispatch(o, e) }
}

#[cfg(test)]
fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/multimedia/fixtures").join(name)
}

#[cfg(test)]
struct App(&'static str);
#[cfg(test)]
impl dux_engine::Source for App {
    fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
        Ok(Arc::new(dux_qml::compile(url, self.0).unwrap()))
    }
}
#[cfg(test)]
fn create(qml: &'static str) -> Obj {
    let e = Engine::new(App(qml));
    dux_quick::register(&e);
    register(&e);
    e.on_warning(|w| panic!("{w}"));
    e.create("file:///Main.qml").unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use player::player as p;
    use std::time::{Duration, Instant};
    const QML: &str = r#"import QtQuick
import QtMultimedia
MediaPlayer {
    loops: 2
    audioOutput: AudioOutput { device: devices.defaultAudioOutput; volume: 0.25 }
    property MediaDevices devices: MediaDevices {}
}"#;
    #[test]
    fn the_end_of_an_engine_waits_for_the_threads_that_hold_it() {
        let o = create(QML);
        let e = o.engine().clone();
        let (alive, over) = (session::alive(&e), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let ends = over.clone();
        std::thread::spawn(move || {
            let _alive = alive;
            std::thread::sleep(Duration::from_millis(100));
            ends.store(true, std::sync::atomic::Ordering::SeqCst)
        });
        o.destroy();
        e.shut_down();
        assert!(over.load(std::sync::atomic::Ordering::SeqCst))
    }
    #[test]
    fn notification_player() {
        let o = create(QML);
        assert_eq!(o.obj(p::AUDIO_OUT).unwrap().num(output::audio::VOLUME), 0.25);
        assert_eq!(o.num(p::LOOPS), 2.);
        o.destroy()
    }
    #[test]
    #[ignore = "requires an audio server and WAV support, and on macOS a main thread that serves its queue"]
    fn replace_loop_replay() {
        let o = create(QML);
        for name in ["missing.wav", "silence.wav"] {
            let url = url::Url::from_file_path(fixture(name)).unwrap();
            o.set(p::SOURCE, Value::Url(url.as_str().into()));
        }
        let start = Instant::now();
        for _ in 0..2 {
            player::control(&o, 1);
            while o.num(p::STATUS) as i32 != 6 {
                o.engine().poll();
                assert_eq!(o.num(p::ERROR), 0., "{}", o.string(p::MESSAGE));
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "status {} pos {}",
                    o.num(p::STATUS),
                    o.num(p::POSITION)
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(o.num(p::POSITION), 200.);
            assert!(!o.flag(p::PLAYING));
        }
        assert!(start.elapsed() >= Duration::from_millis(670));
        o.destroy()
    }
}
