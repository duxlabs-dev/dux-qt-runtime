//! Commands go to the thread owning the native objects. Only a few decoded
//! frames per player can wait for the QML thread, even while the UI is blocked.
use super::*;
use std::{
    collections::{HashMap, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Mutex,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

/// How often to look for a picture that may be there.
const POLL: Duration = Duration::from_millis(6);
/// How often to look for a new position or the end where pictures come by themselves.
const ROUND: Duration = Duration::from_millis(20);
/// So many pictures wait to be shown. A decoder has few buffers, and a picture that is too late is of no use.
const MOST: usize = 4;
/// Fewer have to wait after each so many that were shown, or the screen isn't fast enough to catch up with the sound.
const BEHIND: u32 = 3;
/// Positions are still told often enough with this.
const LONGEST: Duration = Duration::from_millis(50);
/// How long a player is stopped before it lets go of its decoder, and of the memory that one has on the GPU. To play again
/// takes as long as the first time then.
const CALM: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
/// What the end of the engine waits for media threads at most.
const PARTING: Duration = Duration::from_secs(2);

/// Until the time of the next picture, `spent` after one was taken `late`. A fixed wait would add up what each round
/// takes, and skip a picture in the end.
fn wait(picture: Duration, late: f64, rate: f64, spent: Duration) -> Duration {
    if picture.is_zero() {
        return POLL;
    }
    // `max` comes first: it also turns a NaN into 0.
    let left = ((picture.as_secs_f64() - late) / rate).max(0.).min(LONGEST.as_secs_f64());
    let margin = Duration::from_millis(1);
    (Duration::from_secs_f64(left).saturating_sub(spent) + margin).min(LONGEST)
}

/// How the pictures are to be shown, which the decoder leaves to others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// Degrees clockwise, in quarters, and whether they are mirrored after that.
    pub angle: i32,
    pub mirrored: bool,
    /// Width to height of a pixel.
    pub pixel: (u32, u32),
}
impl Default for Look {
    fn default() -> Self {
        Self { angle: 0, mirrored: false, pixel: (1, 1) }
    }
}
impl Look {
    /// The size with square pixels, before it is turned. As in Qt nothing gets smaller.
    pub fn size(&self, (w, h): (u32, u32)) -> (u32, u32) {
        let (x, y) = self.pixel;
        let longer = |of: u32, by: u32, to: u32| (u64::from(of) * u64::from(by) / u64::from(to)).min(1 << 20) as u32;
        match x.cmp(&y) {
            _ if x == 0 || y == 0 => (w, h),
            std::cmp::Ordering::Equal => (w, h),
            std::cmp::Ordering::Greater => (longer(w, x, y), h),
            std::cmp::Ordering::Less => (w, longer(h, y, x)),
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct Info {
    pub duration: i64,
    pub audio: i32,
    pub video: i32,
    pub text: i32,
    /// How long each picture stays at the usual speed. Zero if that isn't known.
    pub picture: Duration,
}
#[derive(Default)]
pub struct Tick {
    pub position: i64,
    pub pixels: Option<Picture>,
    pub look: Look,
    /// How often it went on from its start again without a stop, as `loops` asked.
    pub again: u32,
    pub end: bool,
    /// Seconds of the media since the time of the picture. After a seek or a loop it can be anything.
    pub late: f64,
}

pub enum Command {
    Play(bool),
    /// As a pause, but the picture where it stands won't be asked for.
    Stop,
    Seek(i64, f64),
    Volume(f64),
    Device(String),
    Track(usize, i32),
    /// How often to start again at the end, -1 for ever. A stream that can't leaves it to who hears of the end.
    Loops(i32),
    /// The output didn't draw a picture. With what it takes now.
    Plain(platform::Refused, platform::Takes),
}
pub enum Event {
    Loaded(Info),
    Frame,
    Position(i64),
    Again(u32),
    End,
    Failed(String),
}
/// The pictures that came and weren't shown yet, the oldest first.
#[derive(Default)]
struct Waiting {
    pictures: VecDeque<(Picture, Look)>,
    /// How many were taken while more waited, and how many did when that was last looked at.
    behind: (u32, usize),
}
impl Waiting {
    /// Gives what has to go for it, to be dropped once this isn't locked.
    fn push(&mut self, picture: (Picture, Look)) -> Option<(Picture, Look)> {
        let old = if self.pictures.len() == MOST { self.pictures.pop_front() } else { None };
        self.pictures.push_back(picture);
        old
    }
    fn next(&mut self, latest: bool) -> Option<(Picture, Look)> {
        let (taken, before) = self.behind;
        let (all, looks) = (self.pictures.len(), taken % BEHIND == 0);
        if latest || looks && taken > 0 && all >= before {
            self.pictures.drain(..all.saturating_sub(1));
        }
        let next = self.pictures.pop_front();
        self.behind = if self.pictures.is_empty() { (0, 0) } else { (taken + 1, if looks { all } else { before }) };
        next
    }
}
#[derive(Default)]
struct Queue {
    players: RefCell<HashMap<u64, WeakObj>>,
    queue: Arc<Mutex<Vec<(u64, Event)>>>,
    threads: Threads,
}

/// Each media thread holds a sender for as long as it has native objects. A decoder's library may take itself down when
/// the process exits, so they have to be gone by then.
struct Threads(Option<Sender<()>>, Receiver<()>);

impl Default for Threads {
    fn default() -> Self {
        let (alive, ended) = mpsc::channel();
        Self(Some(alive), ended)
    }
}

impl Drop for Threads {
    fn drop(&mut self) {
        self.0 = None;
        _ = self.1.recv_timeout(PARTING);
    }
}

fn queue(e: &Engine) -> Rc<Queue> {
    e.provided_or(|| {
        e.on_poll(drain);
        Queue::default()
    })
}

/// To be held by a thread while it has native objects: the engine waits for it before it is gone.
pub fn alive(e: &Engine) -> Option<Sender<()>> {
    queue(e).threads.0.clone()
}

fn drain(e: &Engine) {
    let Some(q) = e.provided::<Queue>() else { return };
    if q.queue.lock().unwrap().is_empty() {
        return;
    }
    let events = std::mem::take(&mut *q.queue.lock().unwrap());
    e.later(move || {
        for (id, event) in events {
            let o = q.players.borrow().get(&id).and_then(WeakObj::upgrade);
            if let Some(o) = o {
                dispatch(&o, event)
            }
        }
    });
}
#[derive(Clone)]
pub struct SendEvents {
    id: u64,
    queue: Arc<Mutex<Vec<(u64, Event)>>>,
    wake: dux_scene::Waker,
    waiting: Arc<Mutex<Waiting>>,
}
impl SendEvents {
    fn send(&self, event: Event) {
        self.queue.lock().unwrap().push((self.id, event));
        (self.wake)();
    }
    pub fn show(&self, picture: Picture, look: Look) {
        let old = self.waiting.lock().unwrap().push((picture, look));
        drop(old);
        self.send(Event::Frame)
    }
    /// Those that wait are of another time than what comes next.
    fn forget(&self) {
        let old = std::mem::take(&mut *self.waiting.lock().unwrap());
        drop(old)
    }
    fn run(
        &self,
        rx: Receiver<Command>,
        url: &str,
        target: Option<&str>,
        clip: Option<Arc<audio::Clip>>,
        takes: platform::Takes,
    ) -> Result<(), String> {
        // A clip is in memory as it is, and can't be read again.
        let sleeps = cfg!(target_os = "linux") && clip.is_none();
        let mut stream = if let Some(c) = clip {
            platform::Stream::clip(&c, target.unwrap_or_default())?
        } else {
            platform::Stream::open(url, target, takes)?
        };
        #[cfg(target_os = "linux")]
        stream.hand_to({
            let to = self.clone();
            move |picture, look| to.show(picture, look)
        });
        self.send(Event::Loaded(stream.info));
        let has_video = stream.info.video > 0;
        let (mut playing, mut asleep) = (false, false);
        // For one that is stopped, when it lets go of its decoder.
        let calm = || sleeps.then(|| Instant::now() + CALM);
        let mut rests = calm();
        // What waits is the last picture, which an output may keep once it hears of the end.
        let mut ended = false;
        let mut rate = 1.;
        let mut last = Instant::now();
        let mut last_position = -1;
        let mut shown = false;
        let round = if cfg!(target_os = "linux") { ROUND } else { POLL };
        let mut pause = POLL;
        // While it stands still, the time whose picture is still to come, and how long to look for it.
        let mut still: Option<(i64, Instant)> = None;
        let look = |ms: i64| has_video.then(|| (ms, Instant::now() + Duration::from_millis(500)));
        loop {
            let moves = playing && rate > 0.;
            let command = if moves || still.is_some() {
                match rx.recv_timeout(if has_video { pause } else { ROUND }) {
                    Ok(c) => Some(c),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => None,
                }
            } else if let Some(at) = rests {
                match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(c) => Some(c),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => {
                        #[cfg(target_os = "linux")]
                        stream.sleep();
                        // The first picture comes again.
                        if !ended {
                            self.forget()
                        }
                        (asleep, shown, rests) = (true, false, None);
                        continue;
                    }
                }
            } else if let Ok(c) = rx.recv() {
                Some(c)
            } else {
                break;
            };
            pause = if still.is_some() { POLL } else { round };
            #[cfg(target_os = "linux")]
            if asleep && matches!(command, Some(Command::Play(_) | Command::Plain(..))) {
                stream.wake()?;
                (asleep, rests) = (false, calm())
            }
            match command {
                Some(Command::Stop) => {
                    (playing, ended) = (false, false);
                    if !asleep {
                        stream.play(false)?;
                        rests = rests.or_else(calm)
                    }
                }
                Some(Command::Play(on)) => {
                    (rests, ended) = (None, false);
                    // Once it is open its first picture is there, before it gets going.
                    if cfg!(target_os = "linux")
                        && has_video
                        && !shown
                        && still.is_none()
                        && let Tick { pixels: Some(p), look, .. } = stream.tick()?
                    {
                        self.show(p, look);
                        shown = true
                    }
                    playing = on;
                    stream.play(on && rate > 0.)?;
                    if on {
                        still = None
                    } else if !shown && still.is_none() {
                        still = look(0)
                    }
                }
                Some(Command::Seek(ms, speed)) => {
                    if speed > 0. {
                        ended = false;
                        self.forget();
                        stream.seek(ms, speed)
                    }
                    if (speed > 0.) != (rate > 0.) && playing {
                        stream.play(speed > 0.)?
                    }
                    rate = speed;
                    if !(playing && rate > 0.) && !asleep {
                        still = look(ms)
                    }
                }
                Some(Command::Device(d)) => stream.device(&d),
                Some(Command::Volume(v)) => stream.volume(v),
                Some(Command::Track(k, i)) => stream.track(k, i),
                Some(Command::Loops(n)) => stream.loops(n),
                Some(Command::Plain(refused, takes)) => {
                    let ms = stream.plain(refused, takes)?;
                    if !moves {
                        still = look(ms)
                    }
                }
                None => {
                    let taken = Instant::now();
                    let tick = stream.tick()?;
                    if let Some((ms, until)) = still
                        && (tick.pixels.is_some() && (tick.position - ms).abs() <= 50 || Instant::now() > until)
                    {
                        still = None
                    }
                    if let Some(p) = tick.pixels {
                        if moves {
                            pause = wait(stream.info.picture, tick.late, rate, taken.elapsed())
                        }
                        shown = true;
                        self.show(p, tick.look)
                    }
                    if !moves {
                        continue;
                    }
                    if tick.again > 0 {
                        self.send(Event::Again(tick.again))
                    }
                    if tick.end {
                        (playing, ended, rests) = (false, true, calm());
                        self.send(Event::End);
                    } else if tick.position != last_position && last.elapsed() >= Duration::from_millis(50) {
                        last = Instant::now();
                        last_position = tick.position;
                        self.send(Event::Position(tick.position));
                    }
                }
            }
        }
        Ok(())
    }
}
pub struct Session {
    id: u64,
    // Before the queue, which waits for the thread that this one ends.
    tx: Sender<Command>,
    q: Rc<Queue>,
    waiting: Arc<Mutex<Waiting>>,
    #[cfg(all(test, target_os = "linux"))]
    pub sent: RefCell<Vec<String>>,
}
impl Session {
    /// `takes` says which pictures may come that only a `VideoSurface` draws.
    pub fn new(
        o: &Obj,
        url: String,
        target: Option<String>,
        clip: Option<Arc<audio::Clip>>,
        takes: platform::Takes,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let (session, output) = Self::of(o, tx);
        let alive = session.q.threads.0.clone();
        let result = std::thread::Builder::new().name("media".into()).spawn(move || {
            let _alive = alive;
            let run = || output.run(rx, &url, target.as_deref(), clip, takes);
            // Else the player would wait for ever.
            let done = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err("The media thread crashed".into()));
            if let Err(message) = done {
                output.send(Event::Failed(message))
            }
        });
        if let Err(err) = result {
            session.q.queue.lock().unwrap().push((session.id, Event::Failed(err.to_string())));
            o.engine().waker()();
        }
        session
    }
    /// With what tells it of events.
    fn of(o: &Obj, tx: Sender<Command>) -> (Self, SendEvents) {
        let e = o.engine();
        let q = queue(e);
        let id = e.next_id();
        q.players.borrow_mut().insert(id, o.downgrade());
        let waiting = Arc::default();
        let output = SendEvents { id, queue: q.queue.clone(), wake: e.waker(), waiting: Arc::clone(&waiting) };
        let session = Self {
            id,
            tx,
            q,
            waiting,
            #[cfg(all(test, target_os = "linux"))]
            sent: RefCell::default(),
        };
        (session, output)
    }
    /// One whose pictures come from a test.
    #[cfg(all(test, target_os = "linux"))]
    pub fn of_test(o: &Obj) -> (Self, Came) {
        Self::of(o, mpsc::channel().0)
    }
    pub fn send(&self, c: Command) {
        #[cfg(all(test, target_os = "linux"))]
        match c {
            Command::Seek(ms, rate) => self.sent.borrow_mut().push(format!("seek {ms} at {rate}")),
            Command::Loops(n) => self.sent.borrow_mut().push(format!("loops {n}")),
            _ => (),
        }
        let _ = self.tx.send(c);
    }
    /// The next picture to show, or the `latest` instead of those before it. And whether more wait.
    pub fn frame(&self, latest: bool) -> (Option<(Picture, Look)>, bool) {
        let mut waiting = self.waiting.lock().unwrap();
        (waiting.next(latest), !waiting.pictures.is_empty())
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.q.players.borrow_mut().remove(&self.id);
    }
}

#[cfg(all(test, target_os = "linux"))]
pub type Came = SendEvents;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waits() {
        let ms = Duration::from_millis;
        let at = |late, rate, spent| wait(ms(40), late, rate, ms(spent)).as_micros();
        assert_eq!(at(0.01, 1., 5), 26_000);
        assert_eq!(at(0.01, 2., 5), 11_000);
        assert_eq!(at(0., 1., 60), 1_000);
        for late in [f64::NAN, f64::INFINITY, 1e300, 5.] {
            assert_eq!(at(late, 1., 0), 1_000, "{late}")
        }
        for late in [f64::NEG_INFINITY, -1e300, -5.] {
            assert_eq!(at(late, 1., 0), 50_000, "{late}")
        }
        assert_eq!(at(0., 1e-300, 0), 50_000);
        assert_eq!(wait(Duration::ZERO, 0., 1., ms(0)), POLL);
    }
    #[test]
    fn pixels_that_are_not_square() {
        let of = |pixel, size| Look { pixel, ..Default::default() }.size(size);
        assert_eq!([of((2, 1), (160, 80)), of((1, 2), (162, 80))], [(320, 80), (162, 160)]);
        assert_eq!([of((16, 11), (162, 80)), of((10, 11), (162, 80))], [(235, 80), (162, 88)]);
        assert_eq!([of((0, 1), (4, 2)), of((1, 0), (4, 2)), of((u32::MAX, 1), (4, 2))], [(4, 2), (4, 2), (1 << 20, 2)]);
    }
    #[test]
    #[cfg(target_os = "linux")]
    #[ignore = "requires GStreamer with the WebM and VP8 plugins"]
    fn webm() {
        let url = url::Url::from_file_path(crate::fixture("red.webm")).unwrap();
        let mut player = platform::Stream::open(url.as_str(), None, platform::Takes::default()).unwrap();
        assert_eq!((player.info.duration, player.info.video, player.info.audio), (500, 1, 0));
        player.play(true).unwrap();
        let start = Instant::now();
        let mut frames = 0;
        loop {
            let t = player.tick().unwrap();
            if let Some(platform::Picture::Pixels(p)) = t.pixels {
                frames += 1;
                assert_eq!((p.width, p.height), (64, 32));
                assert!(p.rgba[0] > 220 && p.rgba[1] < 20 && p.rgba[2] < 20 && p.rgba[3] == 255);
            }
            if t.end {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5))
        }
        assert!(frames >= 2);
        player.seek(100, 1.);
        player.play(true).unwrap();
        std::thread::sleep(Duration::from_millis(130));
        let t = player.tick().unwrap();
        assert!(!t.end && t.pixels.is_some());
    }
    #[test]
    #[cfg(target_os = "linux")]
    #[ignore = "requires GStreamer with the WebM and VP8 plugins"]
    fn a_stopped_one_lets_go_of_its_decoder() {
        let path = std::env::temp_dir().join(format!("dux-stopped-{}.webm", std::process::id()));
        std::fs::copy(crate::fixture("red.webm"), &path).unwrap();
        let url = url::Url::from_file_path(&path).unwrap();
        let (sent, woken) = mpsc::channel();
        let output = SendEvents {
            id: 1,
            queue: Arc::default(),
            wake: Arc::new(move || _ = sent.send(())),
            waiting: Arc::default(),
        };
        let (tx, rx) = mpsc::channel();
        let of = output.clone();
        let thread = std::thread::spawn(move || of.run(rx, url.as_str(), None, None, platform::Takes::default()));
        let reads = || {
            let files = std::fs::read_dir("/proc/self/fd").unwrap().flatten();
            files.filter(|f| std::fs::read_link(f.path()).is_ok_and(|f| f == path)).count() > 0
        };
        let pictures = || output.waiting.lock().unwrap().pictures.len();
        let until = |what: &str, done: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !done() {
                assert!(start.elapsed() < Duration::from_secs(5), "{what}");
                _ = woken.recv_timeout(Duration::from_millis(20));
            }
        };
        let ended = || output.queue.lock().unwrap().iter().any(|(_, e)| matches!(e, Event::End));
        let send = |c| tx.send(c).unwrap();
        for stops in [true, false] {
            send(Command::Play(true));
            until("it plays", &|| pictures() > 1 && reads());
            if stops {
                // Paused it keeps its picture.
                send(Command::Play(false));
                std::thread::sleep(CALM + Duration::from_millis(300));
                assert!(reads());
                send(Command::Stop);
                send(Command::Seek(0, 1.));
            } else {
                until("it ends", &ended);
            }
            // What is told meanwhile doesn't keep it awake.
            until("it sleeps", &|| {
                send(Command::Volume(0.3));
                !reads()
            });
            // An output may still want the last one.
            assert_eq!(pictures() > 0, !stops);
            drop(output.waiting.lock().unwrap().next(true));
            send(Command::Volume(0.5));
            send(Command::Stop);
            send(Command::Seek(0, 1.));
            std::thread::sleep(Duration::from_millis(100));
            assert!(!reads() && pictures() == 0, "it isn't woken for that");
        }
        drop(tx);
        thread.join().unwrap().unwrap();
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "requires an audio server"]
    fn silent_effect() {
        let clip = audio::decode(&crate::fixture("silence.wav")).unwrap();
        let mut s = platform::Stream::clip(&clip, "").unwrap();
        s.volume(0.);
        s.play(true).unwrap();
        let now = Instant::now();
        while !s.tick().unwrap().end {
            assert!(now.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(10))
        }
        assert!(now.elapsed() >= Duration::from_millis(100));
    }
}
