//! Flex lines share the Layout attached hints and polish queue with the track layouts.
use super::*;
use dux_scene::Rect;
class! {
    pub(super) FLEX "FlexboxLayout":ITEM,mod flex{
        state: |_|State::new(Mode::Row);
        attached:SELF;
        props{
            DIRECTION "direction":Ty::Int=>Def::Num(2.);
            WRAP "wrap":Ty::Int;
            ITEMS "alignItems":Ty::Int=>Def::Num(1.);
            CONTENT "alignContent":Ty::Int=>Def::Num(4.);
            JUSTIFY "justifyContent":Ty::Int;
            GAP "gap":Ty::Real;
            ROW "rowGap":Ty::Real;
            COLUMN "columnGap":Ty::Real;
        }
        signals{COUNT_CHANGED "countChanged";}
        enums{
            "FlexboxDirection"{Column=0,ColumnReverse=1,Row=2,RowReverse=3}
            "FlexboxWrap"{NoWrap=0,Wrap=1,WrapReverse=2}
            "FlexboxAlignment"{AlignAuto=0,AlignStart=1,AlignCenter=2,AlignEnd=3,AlignStretch=4,AlignBaseline=5,AlignSpaceBetween=6,AlignSpaceAround=7,AlignSpaceEvenly=8}
            "FlexboxJustify"{JustifyStart=0,JustifyCenter=1,JustifyEnd=2,JustifySpaceBetween=3,JustifySpaceAround=4,JustifySpaceEvenly=5}
            "FlexboxEdge"{EdgeLeft=0,EdgeRight=1,EdgeTop=2,EdgeBottom=3,EdgeAll=4,EdgeMax=5}
            "FlexboxGap"{GapRow=0,GapColumn=1,GapAll=2,GapMax=3}
        }
    }
}
class! {
    SELF "FlexboxLayoutAttached",mod own{
        state: |_|Rc::new(Alignment);
        props{ALIGN "alignSelf":Ty::Int;}
    }
}
struct Alignment;
impl Native for Alignment {
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        if let Some(p) = o.parent().filter(item::is_item).and_then(|c| item::parent_item(&c)) {
            dux_quick::polish::request(&p)
        }
    }
}
fn space(kind: i32, extra: f64, count: usize) -> (f64, f64) {
    let n = count as f64;
    match kind {
        1 => (extra / 2., 0.),
        2 => (extra, 0.),
        3 if count > 1 => (0., extra / (n - 1.)),
        4 if count > 0 => (extra / (2. * n), extra / n),
        5 => (extra / (n + 1.), extra / (n + 1.)),
        _ => (0., 0.),
    }
}
struct CellSize {
    item: Obj,
    main: f64,
    /// Of `main`, when it grows.
    max: f64,
    cross: f64,
    align: i32,
    fill: bool,
}
#[derive(Default)]
struct Line {
    start: usize,
    end: usize,
    main: f64,
    cross: f64,
}
/// Shares the free room among the filling cells and gives what is left. As in Qt, a cell that reaches its maximum
/// leaves the rest to the others in the first round only.
fn grow(cells: &mut [CellSize], mut free: f64) -> f64 {
    let mut growing = cells.iter().filter(|c| c.fill).count();
    for cell in cells.iter_mut().filter(|c| c.fill) {
        if cell.main + free / growing as f64 > cell.max {
            free -= cell.max - cell.main;
            cell.main = cell.max;
            cell.fill = false;
            growing -= 1
        }
    }
    let part = free / growing as f64;
    for cell in cells.iter_mut().filter(|c| c.fill) {
        let size = (cell.main + part).min(cell.max);
        free -= size - cell.main;
        cell.main = size
    }
    free
}
pub(super) fn arrange(o: &Obj, children: Vec<Obj>, state: &State) {
    let row = o.num(flex::DIRECTION) >= 2.;
    let reverse = o.num(flex::DIRECTION) as i32 % 2 == 1;
    let gap = |s| if o.num(s) > 0. { o.num(s) } else { o.num(flex::GAP).max(0.) };
    let (gap, line_gap) = if row { (gap(flex::COLUMN), gap(flex::ROW)) } else { (gap(flex::ROW), gap(flex::COLUMN)) };
    let wrap = o.num(flex::WRAP) as i32;
    let mut cells = vec![];
    let mut total = 0.;
    let mut peak: f64 = 0.;
    for child in children.into_iter().filter(item::wants_visible) {
        let a = child.attached(&ATTACHED);
        let size = |j: usize| {
            let pref = a.num(a::PREF_W + j);
            let implicit = child.num(i::IMPLICIT_WIDTH + j);
            let base = if pref >= 0. {
                pref
            } else if implicit > 0. {
                implicit
            } else {
                child.num(i::WIDTH + j)
            };
            base.min(a.num(a::MAX_W + j)).max(a.num(a::MIN_W + j))
        };
        let main = size(usize::from(!row));
        let cross = size(usize::from(row));
        let mut align = child.attached_if(&SELF).map_or(0, |a| a.num(own::ALIGN) as i32);
        if align == 0 {
            align = o.num(flex::ITEMS) as i32
        }
        if !cells.is_empty() {
            total += gap
        }
        total += main;
        peak = peak.max(cross);
        let max = a.num(a::MAX_W + usize::from(!row)).max(main);
        cells.push(CellSize { item: child, main, max, cross, align, fill: a.flag(a::FILL_W + usize::from(!row)) });
    }
    let preferred = if row { Size::new(total, peak) } else { Size::new(peak, total) };
    state.hints.set(Hints { preferred, maximum: Size::new(f64::INFINITY, f64::INFINITY), ..Hints::default() });
    item::set_implicit_size(o, preferred.w, preferred.h);
    if cells.is_empty() {
        return;
    }
    let extent = o.num(if row { i::WIDTH } else { i::HEIGHT });
    let across = o.num(if row { i::HEIGHT } else { i::WIDTH });
    let mut lines = vec![];
    let mut line = Line::default();
    for (index, cell) in cells.iter().enumerate() {
        if wrap != 0 && index > line.start && line.main + gap + cell.main > extent {
            lines.push(line);
            line = Line { start: index, ..Line::default() };
        }
        if index > line.start {
            line.main += gap
        }
        line.main += cell.main;
        line.cross = line.cross.max(cell.cross);
        line.end = index + 1;
    }
    lines.push(line);
    let spare = (across - lines.iter().map(|l| l.cross).sum::<f64>() - line_gap * (lines.len() - 1) as f64).max(0.);
    let align = if wrap == 0 { 4 } else { o.num(flex::CONTENT) as i32 };
    let extra = if align == 4 { spare / lines.len() as f64 } else { 0. };
    let (mut y, dy) = space(
        match align {
            2 => 1,
            3 => 2,
            6..=8 => align - 3,
            _ => 0,
        },
        spare,
        lines.len(),
    );
    for line in lines {
        let cross = line.cross + extra;
        let cells = &mut cells[line.start..line.end];
        let free = grow(cells, (extent - line.main).max(0.));
        let (mut x, dx) = space(o.num(flex::JUSTIFY) as i32, free, cells.len());
        for cell in cells {
            let width = cell.main;
            let height = if cell.align == 4 { cross } else { cell.cross };
            let top = y + match cell.align {
                2 => (cross - height) / 2.,
                3 => cross - height,
                _ => 0.,
            };
            let left = if reverse { extent - x - width } else { x };
            let top = if wrap == 2 { across - top - height } else { top };
            let w = (left + width).round() - left.round();
            let h = (top + height).round() - top.round();
            item::set_geometry(
                &cell.item,
                if row {
                    Rect::new(left.round(), top.round(), w, h)
                } else {
                    Rect::new(top.round(), left.round(), h, w)
                },
            );
            x += width + gap + dx;
        }
        y += cross + line_gap + dy;
    }
}

pub(super) fn count_changed(o: &Obj) {
    o.emit(flex::COUNT_CHANGED, &[])
}
