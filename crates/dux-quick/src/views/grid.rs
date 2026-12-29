//! `GridView`.

use dux_engine::{Obj, Value, class};
use dux_scene::KeyEvent;

use crate::views::list::{KEY_DOWN, KEY_LEFT, KEY_RIGHT, KEY_UP};
use crate::views::place::Shape;
use crate::views::transit::Causes;
use crate::views::view::{ATTACHED, VIEW, step, view};

class! {
    pub GRID_VIEW "GridView": VIEW, mod grid_view {
        attached: GRID_ATTACHED;
        props {
            FLOW "flow": Ty::Enum("Flow");
            CELL_WIDTH "cellWidth": Ty::Real => Def::Num(100.0);
            CELL_HEIGHT "cellHeight": Ty::Real => Def::Num(100.0);
            SNAP "snapMode": Ty::Enum("SnapMode");
        }
        methods {
            "moveCurrentIndexUp()" => |o, _| { toward(o, 0, -1); Ok(Value::Undefined) };
            "moveCurrentIndexDown()" => |o, _| { toward(o, 0, 1); Ok(Value::Undefined) };
            "moveCurrentIndexLeft()" => |o, _| { toward(o, -1, 0); Ok(Value::Undefined) };
            "moveCurrentIndexRight()" => |o, _| { toward(o, 1, 0); Ok(Value::Undefined) };
        }
        enums {
            "Flow" { FlowLeftToRight = 0, FlowTopToBottom = 1 }
            "SnapMode" { NoSnap = 0, SnapToRow = 1, SnapOneRow = 2 }
        }
    }
}

class! {
    pub GRID_ATTACHED "QQuickGridViewAttached": ATTACHED, mod grid_attached {
        kind: Kind::Abstract("");
    }
}

/// Moves the current index a cell to the right and down.
fn toward(o: &Obj, right: i64, down: i64) {
    let s = Shape::of(o);
    let across = |n: i64| if s.mirrored.is_some() { -n } else { n };
    let along = |n: i64| if s.reversed { -n } else { n };
    let lanes = s.lanes as i64;
    let by = match s.axis {
        crate::views::scroll::Axis::Y => across(right) + along(down) * lanes,
        crate::views::scroll::Axis::X => along(right) * lanes + across(down),
    };
    step(o, by);
}

pub fn key(o: &Obj, e: &KeyEvent) -> bool {
    let before = o.num(view::CURRENT_INDEX);
    match e.key {
        KEY_UP => toward(o, 0, -1),
        KEY_DOWN => toward(o, 0, 1),
        KEY_LEFT => toward(o, -1, 0),
        KEY_RIGHT => toward(o, 1, 0),
        _ => {}
    }
    // As in Qt, one that wraps lets no key through.
    o.flag(view::WRAPS) || o.num(view::CURRENT_INDEX) != before
}

/// The row to line the others up from after changes, and its line. `was` and `now` are the indices of the rows there
/// were, without those that went or moved, `start` is where the first line begins and `from` what is in sight. None when
/// none of them is left and others came.
///
/// First the rows go that are gone or moved, then the others come in between.
pub fn after_changes(
    sh: &Shape,
    pitch: f64,
    was: &[usize],
    now: &[Option<usize>],
    (start, from): (f64, f64),
    count: usize,
    causes: &Causes,
) -> Option<(usize, i64)> {
    let line = |i: usize| (i / sh.lanes) as i64;
    let sight = ((from - start) / pitch).floor() as i64;
    let new = causes.new_before(count);
    let Some(first) = now.iter().position(Option::is_some) else {
        let index = (sight.max(0) as usize * sh.lanes).min(count);
        return (new == 0).then(|| (index, line(index)));
    };
    let left: Vec<_> = now.iter().map(|i| i.map(|i| i - causes.new_before(i))).collect();
    let mut at = after_removal(sh, was, &left, first, sight, new == 0);
    let mut index = now[first]?;
    let new_from = |mut i: usize| {
        while i > 0 && causes.is_new(i - 1) {
            i -= 1;
        }
        i
    };
    let ahead = new_from(index);
    let stays = first == 0 && line(was[0]) < sight;
    if ahead < index && first > 0 {
        // What takes the place of the first that is left comes where the rows began.
        at = line(was[0]);
    } else if ahead < index && stays {
        // One above what is in sight keeps its line when it has a place there, whatever went and came before it.
        let place = |i: usize| i % sh.lanes;
        at = if place(index) < place(was[0]) { at + 1 } else { line(was[0]) } + line(ahead) - line(index);
    }
    // Those that come right before another row above what is in sight push the first up.
    let above = was.iter().zip(now).filter(|(i, _)| line(**i) < sight).filter_map(|(_, now)| *now);
    let more: usize = above.filter(|i| !stays || *i > index).map(|i| i - new_from(i)).sum();
    index = ahead;
    Some((index, at - (more / sh.lanes) as i64))
}

/// The line of the first row that is left, at `first`, once others are gone. It takes the place of what went before it,
/// but doesn't leave the lines from the first there was to the first in sight.
fn after_removal(
    sh: &Shape,
    was: &[usize],
    left: &[Option<usize>],
    first: usize,
    sight: i64,
    only_removed: bool,
) -> i64 {
    let line = |i: usize| (i / sh.lanes) as i64;
    let to = left[first].unwrap_or(0);
    if was[first] == to {
        if !only_removed {
            return line(to);
        }
        // Rows made ahead of those that are gone follow what is in sight, or up to there.
        let rows = || was.iter().zip(left);
        let hole = rows().find(|(was, new)| **new != Some(**was)).map_or(0, |(i, _)| i.div_ceil(sh.lanes) as i64);
        let far = i64::from(was.last().is_some_and(|i| line(*i) >= sight)) * i64::MAX;
        let by = rows().filter(|(i, _)| line(**i) >= sight).find_map(|(i, n)| Some(((i - (*n)?) / sh.lanes) as i64));
        return line(to) + by.unwrap_or(far).min(sight - hole).max(0);
    }
    let (old, lane) = (line(was[first]), to % sh.lanes);
    if first == 0 {
        // It makes room for a line before it, unless others above what is in sight go as well.
        let goes = was.iter().zip(left).any(|(i, now)| line(*i) < sight && now.is_none());
        return old - i64::from(lane != was[0] % sh.lanes && !goes);
    }
    let top = line(was[0]);
    (old - i64::from(lane != 0)).clamp(top, sight.max(top))
}
