//! Count the contents of a layer where its image is drawn. A capture by itself
//! can belong to a hidden item, and a fading layer can contain all the text.
use super::{
    App, ClockId, Cmd, Desktop, DisplayList, Duration, Frozen, Instant, MONO, Relaxed, WALL, ipc, ns, scroll_boundary,
    setting,
};
use dux_scene::TextureSource;

pub(super) fn visible_texts(list: &DisplayList) -> usize {
    count(list, |c| matches!(c, Cmd::Text(_)))
}

fn count(list: &DisplayList, leaf: fn(&Cmd) -> bool) -> usize {
    let mut total = 0;
    let mut hidden = 0;
    for cmd in &list.cmds {
        match cmd {
            Cmd::Save { opacity, .. } if hidden != 0 || *opacity <= 0. => hidden += 1,
            Cmd::Restore if hidden != 0 => hidden -= 1,
            _ if hidden != 0 => {}
            Cmd::Child { list, opacity, .. } if *opacity > 0. => total += count(list, leaf),
            Cmd::List(l) | Cmd::Group(l) => total += count(l, leaf),
            Cmd::Image(i) if !i.dst.is_empty() => {
                if let TextureSource::Texture(id) = i.source
                    && let Some(l) = list.cmds.iter().find_map(|c| match c {
                        Cmd::Texture(d) if d.id == id => Some(&d.list),
                        _ => None,
                    })
                {
                    total += count(l, leaf);
                }
            }
            _ if leaf(cmd) => total += 1,
            _ => {}
        }
    }
    total
}

pub(super) fn play(desktop: &Desktop, app: &mut impl App, call: &str) -> Result<(), String> {
    let target = setting("DUX_SCROLL_WINDOW", 1u64)?;
    let min = setting("DUX_OPEN_TEXTS", 1usize)?;
    if min == 0 || call.split_whitespace().count() < 2 {
        return Err("expected a target, method and positive text threshold".into());
    }
    let mut child = ipc(call, std::process::Stdio::null())?;
    // Give the client time to queue the request before the first scripted poll.
    std::thread::sleep(Duration::from_millis(80));
    let mut frames = Vec::new();
    let clock = Frozen::new();
    let began = Instant::now();
    let wall = std::time::SystemTime::now();
    scroll_boundary(1);
    let start = ns(ClockId::ThreadCPUTime);
    for turn in 1..=2000 {
        app.wake();
        desktop.turn_with(|id, frame| {
            if id == target {
                let texts = visible_texts(&frame.list);
                frames.push((turn, texts));
            }
        });
        if frames.last().is_some_and(|&(_, n)| n >= min) {
            break;
        }
        if app.has_incubators() {
            app.incubate_until(Instant::now() + Duration::from_millis(4));
        }
        MONO.fetch_add(4_000_000, Relaxed);
        WALL.fetch_add(4_000_000, Relaxed);
    }
    let elapsed = ns(ClockId::ThreadCPUTime) - start;
    scroll_boundary(2);
    let replayed = (began.elapsed(), wall.elapsed().ok());
    drop(clock);
    for (turn, texts) in &frames {
        println!("open-frame {turn} {texts}");
    }
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                return Err(format!("IPC failed: {status}"));
            }
            break;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err("IPC client timed out".into());
        }
        super::settle(desktop, app, 5);
    }
    let Some(&(turn, texts)) = frames.last().filter(|(_, n)| *n >= min) else {
        return Err(format!("no content on window {target}"));
    };
    let expected = Duration::from_millis((turn - 1) * 4);
    if replayed != (expected, Some(expected)) {
        return Err("opening clocks did not follow replay turns".into());
    }
    println!("open {target} {turn} {} {texts} {elapsed}", frames.len());
    Ok(())
}

#[test]
fn count_only_displayed_layers() {
    use dux_scene::{Color, ImageCmd, Rect, TextureDef, TextureId};
    use std::rc::Rc;
    let rect = Rect::new(0., 0., 12., 16.);
    let id = TextureId(1);
    let list = Rc::new(DisplayList { cmds: vec![Cmd::Fragment { rect, data: Rc::new(()) }] });
    let mut layer = DisplayList {
        cmds: vec![
            TextureDef { id, list, source_rect: rect, size: None, mipmap: false, samples: 1, revision: 0 }.into(),
        ],
    };
    let mark = |c: &Cmd| matches!(c, Cmd::Fragment { .. });
    assert_eq!(count(&layer, mark), 0);
    layer.cmds.push(
        ImageCmd {
            source: TextureSource::Texture(id),
            src: Rect::default(),
            dst: rect,
            radii: [0.; 4],
            sampling: Default::default(),
            tint: Color::WHITE,
        }
        .into(),
    );
    let list = Rc::new(layer);
    let child = |opacity| Cmd::Child { list: list.clone(), opacity, transform: Default::default() };
    let scene = DisplayList {
        cmds: vec![
            child(0.),
            Cmd::Save { opacity: 0., transform: Default::default() },
            child(1.),
            Cmd::Restore,
            child(0.1),
        ],
    };
    assert_eq!(count(&scene, mark), 1);
}
