//! BorderImage nine-slice geometry and scale grid descriptions.
use super::{IMAGE_BASE, ResultImage, fetch, state};
use crate::{
    decode::{self, Request},
    item, worker,
};
use dux_engine::{Native, Obj, Slot, Value, class};
use dux_scene::{Cmd, DisplayList, ImageCmd, Rect};
use std::rc::Rc;

class! {
    pub BORDER "BorderImage":IMAGE_BASE,mod border{
        props{
            GRID "border":Ty::Group(&GRID),flag::CONSTANT|flag::READONLY;
            H "horizontalTileMode":Ty::Enum("TileMode");
            V "verticalTileMode":Ty::Enum("TileMode");
            SIZE "sourceSize":Ty::IntSize,flag::READONLY;
        }
        enums{"TileMode"{Stretch=0,Repeat=1,Round=2}}
    }
}
class! {
    pub GRID "QQuickScaleGrid",mod grid{
        state: |_|Rc::new(Grid);
        props{ LEFT "left":Ty::Int; TOP "top":Ty::Int; RIGHT "right":Ty::Int; BOTTOM "bottom":Ty::Int; }
        notify {
            "leftBorderChanged" => "left";
            "topBorderChanged" => "top";
            "rightBorderChanged" => "right";
            "bottomBorderChanged" => "bottom";
        }
    }
}
struct Grid;
impl Native for Grid {
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        if let Some(p) = o.parent().filter(item::is_item) {
            item::update(&p)
        }
    }
}

fn bands(length: f64, src: f64, a: f64, b: f64, mode: i32) -> Vec<[f64; 4]> {
    let a = a.max(0.).min(src);
    let b = b.max(0.).min(src - a);
    let k = (length / (a + b)).min(1.);
    let (s, d) = (src - a - b, length - (a + b) * k);
    let mut pieces = vec![[0., a, 0., a * k], [src - b, b, length - b * k, b * k]];
    if d > 0. && s > 0. {
        let count = match mode {
            1 | 2 => (d / s).ceil(),
            _ => 1.,
        }
        .clamp(1., 1024.);
        let width = if mode == 1 && count < 1024. { s } else { d / count };
        for i in 0..count as usize {
            let x = i as f64 * width;
            let w = width.min(d - x);
            pieces.push([a, s * w / width, a * k + x, w])
        }
    }
    pieces.retain(|p| p[1] > 0. && p[3] > 0.);
    pieces
}
pub(super) fn slices(o: &Obj, l: &mut DisplayList, cmd: &ImageCmd, k: f64) {
    let Some(b) = o.obj(border::GRID) else { return };
    let xs = bands(cmd.dst.w, cmd.src.w / k, b.num(grid::LEFT), b.num(grid::RIGHT), o.num(border::H) as i32);
    let ys = bands(cmd.dst.h, cmd.src.h / k, b.num(grid::TOP), b.num(grid::BOTTOM), o.num(border::V) as i32);
    for [x, w, u, a] in xs {
        for &[y, h, v, b] in &ys {
            l.cmds.push(Cmd::from(ImageCmd {
                src: Rect::new(x * k, y * k, w * k, h * k),
                dst: Rect::new(u, v, a, b),
                ..cmd.clone()
            }))
        }
    }
}
#[derive(Default)]
struct Description {
    source: String,
    borders: [i32; 4],
    modes: [i32; 2],
}

fn parse(text: &str) -> Result<Description, String> {
    let mut desc = Description { borders: [-1; 4], ..Description::default() };
    for line in text.lines().map(str::trim).filter(|s| !s.is_empty() && !s.starts_with('#')) {
        let Some((key, value)) = line.split_once(':') else { return Err(format!("invalid scale grid line: {line}")) };
        let key = key.trim();
        let value = value.trim().trim_matches('"');
        if let Some(i) = ["border.left", "border.top", "border.right", "border.bottom"].iter().position(|k| *k == key) {
            desc.borders[i] = value.parse().map_err(|_| format!("invalid {key}: {value}"))?;
        } else if key == "source" {
            desc.source = value.to_owned()
        } else if matches!(key, "horizontalTileRule" | "verticalTileRule") {
            desc.modes[usize::from(key == "verticalTileRule")] = match value {
                "Repeat" => 1,
                "Round" => 2,
                "Stretch" => 0,
                _ => return Err(format!("invalid tile rule: {value}")),
            };
        }
    }
    if desc.source.is_empty() || desc.borders.iter().any(|&v| v < 0) {
        return Err("a scale grid requires a source and four non-negative borders".into());
    }
    Ok(desc)
}

pub(super) fn load(o: &Obj, mut r: Request, generation: u64, apply: impl FnOnce(&Obj, ResultImage) + 'static) {
    use super::image_base::{CACHE, PROGRESS, STATUS};
    o.set_together(&[(PROGRESS, 0.into()), (STATUS, 2.into())]);
    let url = r.url.clone();
    let done = worker::reply(o, move |o, result: Result<Description, String>| {
        if state(o).generation.get() != generation {
            return;
        }
        let desc = match result {
            Ok(desc) => desc,
            Err(e) => return apply(o, Err(e)),
        };
        let [left, top, right, bottom] = desc.borders;
        if let Some(grid) = o.obj(border::GRID) {
            grid.set_together(&[
                (grid::LEFT, left.into()),
                (grid::TOP, top.into()),
                (grid::RIGHT, right.into()),
                (grid::BOTTOM, bottom.into()),
            ]);
        }
        if state(o).generation.get() != generation {
            return;
        }
        o.set_together(&[(border::H, desc.modes[0].into()), (border::V, desc.modes[1].into())]);
        if state(o).generation.get() != generation {
            return;
        }
        r.url = dux_engine::link::resolve_url(&r.url, &desc.source);
        fetch(o, r, o.flag(CACHE), apply)
    });
    worker::submit(move || {
        let result = decode::path(&url)
            .and_then(|path| decode::read(&path).map_err(|e| e.to_string()))
            .and_then(|bytes| parse(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?));
        done(result.map_err(|e| format!("{url}: {e}")));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_crops_last_tile_and_round_redistributes_width() {
        let repeat = bands(29., 14., 2., 4., 1);
        assert_eq!(&repeat[2..], &[[2., 8., 2., 8.], [2., 8., 10., 8.], [2., 7., 18., 7.]]);
        let round = bands(28., 14., 2., 4., 2);
        assert_eq!(round.len(), 5);
        for b in &round[2..] {
            assert_eq!(b[1], 8.);
            assert_eq!(b[3], 22. / 3.);
        }
        let small = bands(3., 14., 2., 4., 0);
        assert_eq!(small, [[0., 2., 0., 1.], [10., 4., 1., 2.]]);
    }
    #[test]
    fn description_requires_complete_grid() {
        assert!(parse("source: panel.png").is_err());
        let d =
            parse("border.left: 1\nborder.top: 2\nborder.right: 3\nborder.bottom: 4\nsource: ../panel.png").unwrap();
        assert_eq!(d.source, "../panel.png");
        assert_eq!(d.borders, [1, 2, 3, 4]);
        assert_eq!(d.modes, [0, 0]);
    }
}
