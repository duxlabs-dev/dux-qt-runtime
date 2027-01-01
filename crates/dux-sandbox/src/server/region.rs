//! Areas made of rectangles.

use super::limits;
use crate::window::Area;

/// Coordinates a worker may send for a rectangle, wide enough for the largest buffer.
const FAR: i32 = 1 << 20;

/// The part of a rectangle a worker sent that is near enough to count. `None` if there is nothing in it.
pub fn near(x: i32, y: i32, width: i32, height: i32) -> Option<Area> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let side = |from: i32, length: i32| {
        let start = from.clamp(-FAR, FAR);
        (start, from.saturating_add(length).clamp(-FAR, FAR) - start)
    };
    let ((x, width), (y, height)) = (side(x, width), side(y, height));
    (width > 0 && height > 0).then_some(Area { x, y, width, height })
}

pub fn around(one: Area, other: Area) -> Area {
    let side = |from: i32, length: i32, other: i32, other_length: i32| {
        let start = from.min(other);
        (start, (from + length).max(other + other_length) - start)
    };
    let (x, width) = side(one.x, one.width, other.x, other.width);
    let (y, height) = side(one.y, one.height, other.y, other.height);
    Area { x, y, width, height }
}

/// The part of an area in a picture of this size.
pub fn within(area: Area, size: (i32, i32)) -> Option<Area> {
    let side = |from: i32, length: i32, size: i32| {
        let start = from.clamp(0, size);
        (start, (from + length).clamp(0, size) - start)
    };
    let ((x, width), (y, height)) = (side(area.x, area.width, size.0), side(area.y, area.height, size.1));
    (width > 0 && height > 0).then_some(Area { x, y, width, height })
}

/// Rows that are the same from one line to another, as the stretches that are in them.
#[derive(Clone, Debug, PartialEq)]
struct Band {
    from: i32,
    to: i32,
    spans: Vec<(i32, i32)>,
}

/// Bands from the top to the bottom, no two next to each other that could be one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    bands: Vec<Band>,
    /// Of all bands together.
    spans: usize,
}

impl Region {
    pub fn is_too_complex(&self) -> bool {
        self.spans > limits::REGION_RECTS
    }

    pub fn areas(&self) -> Vec<Area> {
        let areas = self.bands.iter().flat_map(|band| {
            band.spans.iter().map(|(from, to)| Area {
                x: *from,
                y: band.from,
                width: to - from,
                height: band.to - band.from,
            })
        });
        areas.collect()
    }

    pub fn add(&mut self, area: Area) {
        self.change(area, true);
    }

    pub fn subtract(&mut self, area: Area) {
        self.change(area, false);
    }

    fn change(&mut self, area: Area, add: bool) {
        let (top, bottom) = (area.y, area.y + area.height);
        let span = (area.x, area.x + area.width);
        // What is above stays. Most regions come from the top to the bottom, so that is nearly all of it.
        let mut bands = std::mem::take(&mut self.bands);
        let above = bands.partition_point(|band| band.to < top);
        let others = bands.split_off(above);
        let count = |bands: &[Band]| bands.iter().map(|band| band.spans.len()).sum::<usize>();
        self.spans -= count(&others);
        let mut push = |from: i32, to: i32, spans: Vec<(i32, i32)>| {
            if from >= to || spans.is_empty() {
                return;
            }
            match bands.last_mut() {
                Some(last) if last.to == from && last.spans == spans => last.to = to,
                _ => bands.push(Band { from, to, spans }),
            }
        };
        let new = |spans: &[(i32, i32)]| if add { with(spans, span) } else { without(spans, span) };
        // How far down the area is done with.
        let mut done = top;
        for Band { from, to, spans } in others {
            if to <= top || from >= bottom {
                if from >= bottom {
                    push(done, bottom, new(&[]));
                    done = bottom;
                }
                push(from, to, spans);
                continue;
            }
            push(from, top, spans.clone());
            push(done, from, new(&[]));
            push(from.max(top), to.min(bottom), new(&spans));
            push(bottom, to, spans);
            done = to.min(bottom);
        }
        push(done, bottom, new(&[]));
        self.spans += count(&bands[above..]);
        self.bands = bands;
    }
}

fn with(spans: &[(i32, i32)], mut new: (i32, i32)) -> Vec<(i32, i32)> {
    let mut all = Vec::with_capacity(spans.len() + 1);
    for span in spans {
        if span.1 < new.0 || span.0 > new.1 {
            all.push(*span);
        } else {
            new = (new.0.min(span.0), new.1.max(span.1));
        }
    }
    all.insert(all.partition_point(|span| *span < new), new);
    all
}

fn without(spans: &[(i32, i32)], gone: (i32, i32)) -> Vec<(i32, i32)> {
    let parts = spans.iter().flat_map(|(from, to)| [(*from, (*to).min(gone.0)), ((*from).max(gone.1), *to)]);
    parts.filter(|(from, to)| from < to).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against a picture of each point.
    #[test]
    fn a_region_has_the_points_of_its_rectangles() {
        let mut region = Region::default();
        let mut points = [[false; 24]; 24];
        // Numbers without a pattern, the same each time.
        let mut seed = 7u32;
        let mut next = |most: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            ((seed >> 16) % most) as i32
        };
        for step in 0..2000 {
            let area = Area { x: next(20), y: next(20), width: 1 + next(4), height: 1 + next(4) };
            let add = next(5) > 1;
            if add {
                region.add(area)
            } else {
                region.subtract(area)
            }
            for y in area.y..area.y + area.height {
                for x in area.x..area.x + area.width {
                    points[y as usize][x as usize] = add;
                }
            }
            let mut count = [[0; 24]; 24];
            for area in region.areas() {
                for y in area.y..area.y + area.height {
                    for x in area.x..area.x + area.width {
                        count[y as usize][x as usize] += 1;
                    }
                }
            }
            assert_eq!(count, points.map(|row| row.map(i32::from)), "after {step} steps");
            assert_eq!(region.spans, region.areas().len());
        }
    }
}
