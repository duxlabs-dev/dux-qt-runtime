use super::*;
pub(super) fn play(d: &Desktop, a: &mut impl App) -> Result<(), String> {
    let var = |s: &str| env::var(format!("DUX_TAIL_{s}")).unwrap_or_default();
    let pre = var("PRE");
    if !pre.is_empty() {
        let mut c = ipc(&pre, Stdio::inherit())?;
        settle(d, a, 850);
        if !c.try_wait().map_err(|e| e.to_string())?.is_some_and(|s| s.success()) {
            return Err("setup IPC failed".into());
        }
    }
    let id = setting("DUX_SCROLL_WINDOW", 1)?;
    let w = d.window(id);
    if w.is_none() && (var("ACTION") != "open" || !var("MODE").is_empty()) {
        return Err(format!("missing window {id}"));
    }
    let pos = Point::new(setting("DUX_SCROLL_X", 700.)?, setting("DUX_SCROLL_Y", 540.)?);
    let begin = Instant::now();
    let input = |e| {
        w.as_ref().unwrap().handler.input(e);
    };
    let key = |key, text: &str, modifiers| {
        for pressed in [true, false] {
            input(InputEvent::Key(dux_scene::KeyEvent {
                key,
                plain: key,
                text: text.into(),
                modifiers,
                pressed,
                repeat: false,
                scan_code: 0,
                time_ms: begin.elapsed().as_millis() as _,
            }))
        }
    };
    let none = Modifiers::NONE;
    let action = var("ACTION");
    if !matches!(action.as_str(), "open" | "type" | "wheel" | "month" | "folder") {
        return Err("unknown tail action".into());
    }
    if action != "open" && pre.is_empty() && env::var_os("DUX_SCROLL_KEEP_SIZE").is_none() {
        w.as_ref().unwrap().set_size(Size::new(1910., 1140.));
        settle(d, a, 300);
    }
    if !var("MODE").is_empty() {
        let m = var("MODE");
        key(m.as_bytes()[0] as u32, &m, if !var("CTRL").is_empty() { Modifiers::CONTROL } else { none });
        settle(d, a, 600);
    }
    if action == "folder" {
        key(76, "l", Modifiers::CONTROL);
        settle(d, a, 200);
        key(65, "a", Modifiers::CONTROL);
        key(86, &format!("{}/big", env::var("HOME").unwrap()), none);
        settle(d, a, 250);
    }
    if action == "wheel" {
        input(InputEvent::PointerMove { pos, modifiers: none, time_ms: 0 });
        settle(d, a, 300);
    }
    let call = var("CALL");
    let client = if !call.is_empty() {
        let c = ipc(&call, Stdio::inherit())?;
        std::thread::sleep(Duration::from_millis(80));
        Some(c)
    } else {
        None
    };
    let cpu = || ns(ClockId::ThreadCPUTime);
    let delta = setting("DUX_TAIL_DY", 6.)?;
    let notice = !var("NOTICE").is_empty();
    let mut notice_child = None;
    let mut log = Vec::with_capacity(4000);
    let mut n: usize = 0;
    let mut due = 0;
    let mut pending = 0;
    let start = Instant::now();
    let duration = if action == "wheel" { 2400000 } else { 800000 };
    while start.elapsed().as_micros() < duration {
        let t = start.elapsed().as_micros();
        let b = cpu();
        let mut event = 0;
        if t >= due {
            match action.as_str() {
                "wheel" if n < 240 => {
                    if n.is_multiple_of(60) {
                        input(InputEvent::Wheel {
                            pos,
                            angle: Point::new(0., 0.),
                            pixels: None,
                            phase: ScrollPhase::Begin,
                            inverted: false,
                            modifiers: none,
                            time_ms: (t / 1000) as _,
                        });
                    }
                    let y = if (n / 60).is_multiple_of(2) { -delta } else { delta };
                    input(InputEvent::Wheel {
                        pos,
                        angle: Point::new(0., 2. * y),
                        pixels: Some(Point::new(0., y)),
                        phase: ScrollPhase::Update,
                        inverted: false,
                        modifiers: none,
                        time_ms: (t / 1000) as _,
                    });
                    if notice && n == 80 {
                        notice_child = Some(
                            Command::new("notify-send")
                                .args(["Replay", "Incoming message"])
                                .spawn()
                                .map_err(|e| e.to_string())?,
                        );
                    }
                    due = t + 8333;
                    event = n + 1;
                    n += 1;
                }
                "type" if n < 5 => {
                    let ch = b"appli"[n];
                    key(ch.to_ascii_uppercase() as _, &(ch as char).to_string(), none);
                    n += 1;
                    event = n;
                    due = n as u128 * 40000;
                }
                "month" if n == 0 => {
                    key(0x1000017, "", none);
                    n = 1;
                    event = 1;
                }
                "folder" if n == 0 => {
                    key(0x1000004, "\r", none);
                    n = 1;
                    event = 1;
                }
                _ => {}
            }
        }
        a.wake();
        let mut frames = Vec::new();
        d.turn_with(|i, f| {
            let z = opening::visible_texts(&f.list);
            frames.push((i, z));
        });
        if a.has_incubators() {
            a.incubate_until(Instant::now() + Duration::from_micros(4166));
        }
        let cost = cpu() - b;
        let end = start.elapsed().as_micros();
        pending += cost;
        let frame = if frames.is_empty() { 0 } else { std::mem::take(&mut pending) };
        log.push((t, end, cost, frame, event, frames));
        std::thread::sleep(Duration::from_micros(450));
    }
    for (t, end, cost, frame, event, frames) in log {
        print!("T {t} {end} {cost} {frame} {event}");
        for (i, z) in frames {
            print!(" {i}:{z}");
        }
        println!();
    }
    for mut child in [client, notice_child].into_iter().flatten() {
        if !child.try_wait().map_err(|e| e.to_string())?.is_some_and(|s| s.success()) {
            return Err("client failed or timed out".into());
        }
    }
    Ok(())
}
