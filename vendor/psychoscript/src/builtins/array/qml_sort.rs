//! Comparison order observed with Qt 6.12's Array.sort. Equal keys can cross
//! during partitioning, so a stable sort gives different delegate orders.
use super::*;

pub(super) fn active(vm: &Vm, fr: Frame) -> bool {
    vm.live.is_some() && fr.index(vm, SORT_TARGET) == SORT_IN_PLACE
}

// The current partition uses the merge cursors. The auxiliary buffer holds
// deferred ranges, two indices each. Every one has at least two elements.
const ENDS: usize = 0;
const FIRST: usize = 1;
const LAST: usize = 2;
const LEFT: usize = 3;
const RIGHT: usize = 4;
const PLACE: usize = 5;

/// The values to compare after one comparison that can't have been the last one. `None` has changed nothing.
#[inline(always)]
pub(super) fn next_within(vm: &mut Vm, fr: Frame, less: bool) -> Option<(Slot, Slot)> {
    let (state, work) = vm.stack.get_mut(fr.base()..)?.split_first_chunk_mut::<SORT_WORK>()?;
    let at = |k: usize| state[k].f() as usize;
    let (phase, high) = (at(SORT_MIDDLE), at(SORT_HIGH));
    if phase != LEFT && phase != RIGHT {
        if at(SORT_M) == 0 {
            return None;
        }
        let (a, b) = next(vm, fr, Some(less))?;
        return Some((fr.slot(vm, SORT_WORK + a), fr.slot(vm, SORT_WORK + b)));
    }
    // Most are of the two cursors of a partition that walk towards each other.
    let (mut l, mut r) = (at(SORT_LEFT), at(SORT_RIGHT));
    let mut to = phase;
    match (phase == LEFT, less) {
        (true, true) => l += 1,
        (true, false) => to = RIGHT,
        (false, true) => r -= 1,
        (false, false) => {
            work.swap(l, r);
            l += 1;
            r -= 1;
            to = LEFT;
        }
    }
    if l >= r {
        to = PLACE;
    }
    state[SORT_LEFT] = Slot::index(l);
    state[SORT_RIGHT] = Slot::index(r);
    state[SORT_MIDDLE] = Slot::index(to);
    let pivot = work[high - 1];
    Some(if to == RIGHT { (pivot, work[r]) } else { (work[l], pivot) })
}

/// Resume after one comparison and return the next pair of indices.
pub(super) fn next(vm: &mut Vm, fr: Frame, less: Option<bool>) -> Option<(usize, usize)> {
    let n = fr.index(vm, SORT_N);
    if n < 2 {
        return None;
    }
    let mut pending = fr.index(vm, SORT_M);
    let mut low = fr.index(vm, SORT_LOW);
    let mut high = fr.index(vm, SORT_HIGH);
    let mut l = fr.index(vm, SORT_LEFT);
    let mut r = fr.index(vm, SORT_RIGHT);
    let mut phase = fr.index(vm, SORT_MIDDLE);
    let work = fr.base() + SORT_WORK;
    let aux = SORT_WORK + n;
    let mid = low + (high - low) / 2;
    let mut swap = |a, b| vm.stack.swap(work + a, work + b);
    if let Some(less) = less {
        match phase {
            ENDS => {
                if less {
                    swap(low, high - 1);
                }
                if high - low == 2 {
                    high = low;
                } else {
                    phase = FIRST;
                }
            }
            FIRST => {
                if less {
                    swap(mid, low);
                }
                phase = LAST;
            }
            LAST => {
                if less {
                    swap(mid, high - 1);
                }
                if high - low > 3 {
                    swap(mid, high - 1);
                    l = low;
                    r = high - 2;
                    phase = LEFT;
                } else {
                    high = low;
                    phase = ENDS;
                }
            }
            LEFT => {
                if less {
                    l += 1;
                } else {
                    phase = RIGHT;
                }
            }
            RIGHT => {
                if less {
                    r -= 1;
                } else {
                    swap(l, r);
                    l += 1;
                    r -= 1;
                    phase = LEFT;
                }
            }
            PLACE => {
                let pivot = l + usize::from(less);
                swap(pivot, high - 1);
                // A comparator can observe that the left partition runs first.
                if high - pivot > 2 {
                    fr.set_index(vm, aux + pending, pivot + 1);
                    fr.set_index(vm, aux + pending + 1, high);
                    pending += 2;
                }
                high = pivot;
                phase = ENDS;
            }
            _ => unreachable!(),
        }
        if high - low < 2 {
            if pending == 0 {
                return None;
            }
            pending -= 2;
            low = fr.index(vm, aux + pending);
            high = fr.index(vm, aux + pending + 1);
        }
    } else {
        high = n;
    }
    if matches!(phase, LEFT | RIGHT) && l >= r {
        phase = PLACE;
    }
    for (slot, value) in [
        (SORT_M, pending),
        (SORT_LOW, low),
        (SORT_HIGH, high),
        (SORT_MIDDLE, phase),
        (SORT_LEFT, l),
        (SORT_RIGHT, r),
    ] {
        fr.set_index(vm, slot, value);
    }
    let mid = low + (high - low) / 2;
    Some(match phase {
        ENDS => (high - 1, low),
        FIRST => (mid, low),
        LAST => (high - 1, mid),
        LEFT | PLACE => (l, high - 1),
        RIGHT => (high - 1, r),
        _ => unreachable!(),
    })
}
