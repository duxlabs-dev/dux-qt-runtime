//! Input and timing for the headless scroll example. See tests/perf/scroll/README.md.
use std::cell::Cell;
use std::env;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use dux_rune::headless::{Desktop, Headless};
use dux_scene::{App, Cmd, DisplayList, Frame, InputEvent, Modifiers, Point, ScrollPhase, Size, Window};
use rustix::time::{ClockId, clock_gettime};

const TICK: u64 = 2_777_667;
const FRAMES: usize = 80;
static MONO: AtomicU64 = AtomicU64::new(0);
static WALL: AtomicU64 = AtomicU64::new(0);
thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static POLLS: Cell<usize> = const { Cell::new(0) };
}

pub fn start() {
    ENABLED.set(true);
    crate::main();
}

pub(crate) fn enabled() -> bool {
    ENABLED.get()
}
pub(crate) fn poll() {
    POLLS.set(POLLS.get() + 1);
}
pub fn monotonic_ns() -> u64 {
    MONO.load(Relaxed)
}
pub fn wall_ns() -> u64 {
    WALL.load(Relaxed)
}

fn ns(id: ClockId) -> u64 {
    let t = clock_gettime(id);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

struct Frozen;

impl Frozen {
    fn new() -> Self {
        // Start on a whole second so every replay rounds Date.now() the same way.
        WALL.store((ns(ClockId::Realtime) / 1_000_000_000 + 1) * 1_000_000_000, Relaxed);
        MONO.store(ns(ClockId::Monotonic), Relaxed);
        Self
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        MONO.store(0, Relaxed);
        WALL.store(0, Relaxed);
    }
}

fn settle(desktop: &Desktop, app: &mut impl App, ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    loop {
        desktop.turn();
        app.wake();
        let now = Instant::now();
        if now >= until {
            break;
        }
        let next = desktop.next_due().into_iter().chain(app.deadline()).min().unwrap_or(until).min(until);
        if app.has_incubators() {
            app.incubate_until(next.min(now + Duration::from_micros(4166)));
        } else if !app.idle(next) && next > now {
            std::thread::park_timeout(next - now);
        }
    }
}

fn tick(app: &mut impl App) {
    if app.has_incubators() {
        app.incubate_until(Instant::now() + Duration::from_micros(4166));
    }
    app.idle(Instant::now());
    MONO.fetch_add(TICK, Relaxed);
    WALL.fetch_add(TICK, Relaxed);
}

fn texts(list: &DisplayList) -> usize {
    list.cmds
        .iter()
        .map(|cmd| match cmd {
            Cmd::List(l) | Cmd::Group(l) | Cmd::Child { list: l, .. } => texts(l),
            Cmd::Text(_) => 1,
            _ => 0,
        })
        .sum()
}

#[inline(never)]
fn scroll_boundary(n: u8) {
    std::hint::black_box(n);
}

struct Gesture<'a, A> {
    window: &'a Headless,
    app: &'a mut A,
    ids: fn(&A) -> Option<u64>,
    pos: Point,
    start: Instant,
    last: Option<Frame>,
}

#[derive(Default, Clone, Copy)]
struct Sample {
    ids: u64,
    texts: usize,
    cpu: u64,
}

impl<A: App> Gesture<'_, A> {
    fn wheel(&self, dy: Option<f64>) {
        self.window.handler.input(InputEvent::Wheel {
            pos: self.pos,
            angle: Point::new(0., 2. * dy.unwrap_or_default()),
            pixels: dy.map(|y| Point::new(0., y)),
            phase: if dy.is_some() { ScrollPhase::Update } else { ScrollPhase::Begin },
            inverted: false,
            modifiers: Modifiers::NONE,
            time_ms: self.start.elapsed().as_millis() as u64,
        });
    }

    fn scroll(&mut self, dy: f64, samples: &mut [Sample]) -> Result<(), String> {
        self.wheel(None);
        for sample in samples {
            let cpu = ns(ClockId::ThreadCPUTime);
            let before = (self.ids)(self.app).ok_or("no running configuration")?;
            for _ in 0..2 {
                self.wheel(Some(dy));
                self.app.wake();
                tick(self.app);
            }
            tick(self.app);
            let frame = self.window.handler.frame(Instant::now()).ok_or("missing frame during scroll")?;
            sample.texts = texts(&frame.list);
            self.last = Some(frame);
            self.app.wake();
            sample.cpu = ns(ClockId::ThreadCPUTime) - cpu;
            sample.ids = (self.ids)(self.app).and_then(|id| id.checked_sub(before)).ok_or("configuration changed")?;
        }
        Ok(())
    }
}

fn setting<T: std::str::FromStr>(key: &str, default: T) -> Result<T, String> {
    match env::var(key) {
        Ok(v) => v.parse().map_err(|_| format!("bad {key}")),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(_) => Err(format!("bad {key}")),
    }
}

fn ipc(call: &str, out: Stdio) -> Result<Child, String> {
    Command::new(env::current_exe().map_err(|e| e.to_string())?)
        .args(["ipc", "--pid", &std::process::id().to_string(), "call"])
        .args(call.split_whitespace())
        .stdout(out)
        .spawn()
        .map_err(|e| e.to_string())
}

#[path = "opening.rs"]
mod opening;
#[path = "tails.rs"]
mod tails;

fn instrument(desktop: &Desktop, app: &mut impl App) -> Result<(), String> {
    if let Some(prefix) = env::var_os("DUX_SCROLL_VGDB") {
        let mut child = Command::new("vgdb")
            .arg(format!("--vgdb-prefix={}", std::path::Path::new(&prefix).display()))
            .arg(format!("--pid={}", std::process::id()))
            .args(["instrumentation", "on"])
            .spawn()
            .map_err(|e| e.to_string())?;
        settle(desktop, app, 500);
        if !child.try_wait().map_err(|e| e.to_string())?.is_some_and(|s| s.success()) {
            return Err("could not start Callgrind".into());
        }
    } else {
        settle(desktop, app, 500);
    }
    Ok(())
}

pub(crate) fn play<A: App>(desktop: &Desktop, app: &mut A, ids: fn(&A) -> Option<u64>) -> Result<(), String> {
    if env::var("DUX_PROFILE_NO_DRAW").as_deref() != Ok("1") {
        return Err("set DUX_PROFILE_NO_DRAW=1".into());
    }
    let start = Instant::now();
    desktop.replay_screen.set(Size::new(1920., 1200.));
    app.start();
    settle(desktop, app, setting("DUX_SCROLL_WAIT", 10500)?);
    if env::var_os("DUX_TAIL_ACTION").is_some() {
        return tails::play(desktop, app);
    }
    if let Ok(call) = env::var("DUX_OPEN_IPC") {
        instrument(desktop, app)?;
        return opening::play(desktop, app, &call);
    }
    if let Ok(call) = env::var("DUX_SCROLL_IPC") {
        let mut child = ipc(&call, Stdio::inherit())?;
        settle(desktop, app, 5000);
        if !child.try_wait().map_err(|e| e.to_string())?.is_some_and(|s| s.success()) {
            return Err("opening the window by IPC failed".into());
        }
    }
    let id = setting("DUX_SCROLL_WINDOW", 1)?;
    let window = desktop.window(id).ok_or_else(|| format!("no window {id}"))?;
    if env::var_os("DUX_SCROLL_KEEP_SIZE").is_none() {
        window.set_size(Size::new(1910., 1140.));
        settle(desktop, app, 500);
    }
    let pos = Point::new(setting("DUX_SCROLL_X", 700.)?, setting("DUX_SCROLL_Y", 540.)?);
    window.handler.input(InputEvent::PointerMove {
        pos,
        modifiers: Modifiers::NONE,
        time_ms: start.elapsed().as_millis() as u64,
    });
    settle(desktop, app, 2200);
    instrument(desktop, app)?;
    let mut gesture = Gesture { window: &window, app, ids, pos, start, last: None };
    let mut warm = [Sample::default(); 50];
    let mut samples = [Sample::default(); FRAMES];
    let clock = Frozen::new();
    let began = Instant::now();
    gesture.scroll(-9., &mut warm[..10])?;
    gesture.scroll(-9., &mut warm)?;
    gesture.scroll(9., &mut warm)?;
    if began.elapsed() != Duration::from_nanos(110 * 3 * TICK) {
        return Err("monotonic clock did not follow input".into());
    }
    POLLS.set(0);
    let began = Instant::now();
    let wall = std::time::SystemTime::now();
    scroll_boundary(1);
    gesture.scroll(-9., &mut samples[..40])?;
    gesture.scroll(9., &mut samples[40..])?;
    scroll_boundary(2);
    let elapsed = Duration::from_nanos(FRAMES as u64 * 3 * TICK);
    if began.elapsed() != elapsed || wall.elapsed().ok() != Some(elapsed) {
        return Err("replay clocks did not follow input".into());
    }
    drop(clock);
    let polls = POLLS.get();
    if polls != 3 * FRAMES {
        return Err(format!("expected {} polls, got {polls}", 3 * FRAMES));
    }
    for (i, s) in samples.iter().enumerate() {
        println!("frame {} {} {} {}", i + 1, s.ids, s.texts, s.cpu);
    }
    println!("scroll {} {polls} {}", samples.len(), samples.iter().map(|s| s.cpu).sum::<u64>() / FRAMES as u64);
    Ok(())
}

#[test]
fn three_ticks_per_frame_advance_both_clocks() {
    struct Idle;
    impl App for Idle {
        fn start(&mut self) {}
        fn wake(&mut self) {
            panic!("unexpected deadline");
        }
        fn deadline(&self) -> Option<Instant> {
            None
        }
        fn event(&mut self, _: dux_scene::AppEvent) {}
    }
    let frozen = Frozen::new();
    let (mono, wall) = (monotonic_ns(), wall_ns());
    assert_eq!(wall % 1_000_000_000, 0);
    for _ in 0..FRAMES {
        for _ in 0..3 {
            tick(&mut Idle);
        }
    }
    assert_eq!(monotonic_ns() - mono, 666_640_080);
    assert_eq!(wall_ns() - wall, 666_640_080);
    drop(frozen);
    assert_eq!((monotonic_ns(), wall_ns()), (0, 0));
}
