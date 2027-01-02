//! The instructions programs spend their time in, on the operands they usually get, in a loop of their own.
//!
//! `Vm::run_frames` knows every instruction and every operand, and is too large for a compiler to keep the place in
//! the code and in the stack in registers: each instruction then waits for the one before it to store them. This loop
//! is small enough. It has no semantics of its own: an instruction or an operand it doesn't know, a limit about to be
//! reached and anything that may throw or stop the run it leaves, untouched, to `run_frames`.

use std::hint::cold_path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::{
    Frame, FrameKind, HINT_MASK, Handler, Heap, MAX_DEPTH, NATIVE_FUEL, NO_YIELD, PROTO_HINT_BIT,
    Vm, arith_num, compare, fast_index, spare_frame, to_i32,
};
use crate::builtins::array::{call_arguments, next_call};
use crate::bytecode::{self as bc, Arith, FuncProto, How, Op};
use crate::host_object::{Fit, Target};
use crate::native::NativeOp;
use crate::object::*;
use crate::shape::ShapeTable;
use crate::strings::Strings;
use crate::value::{Id, Slot, Value};

/// Operands an expression can stack up here. What needs more goes on in `run_frames`.
const ROOM: usize = 16;

#[inline(always)]
fn make_room(stack: &mut Vec<Slot>) {
    stack.extend_from_slice(&[Slot::UNDEF; ROOM]);
}

#[cold]
fn new_frame(func: &Arc<FuncProto>, upvals: &Arc<[u32]>) -> Box<Frame> {
    Box::new(Frame {
        func: func.clone(),
        pc: 0,
        base: 0,
        upvals: upvals.clone(),
        hbase: 0,
        extra: Box::default(),
        argc: 0,
        kind: FrameKind::Normal,
        is_base: false,
        yield_pc: NO_YIELD,
        depth: 0,
    })
}

/// What came of a call.
enum Call {
    /// It ended without a frame, and its result is on the stack where the function was.
    Done,
    /// Its frame is the innermost now, with so many locals and operands.
    Runs(usize),
}

/// How far a function got without a frame of its own.
enum Light {
    Returned(Slot),
    /// The instruction at `pc` needs one, where so many locals and operands are there.
    Stopped {
        pc: usize,
        sp: usize,
    },
}

/// Whether a function may come to its end in `run_light`: no loop, and nothing on the way that always needs a frame.
/// Long ones aren't looked through for it.
pub(crate) fn may_end_light(code: &[Op]) -> bool {
    if code.len() > 2000 {
        return false;
    }
    let (mut seen, mut rest) = (vec![false; code.len()], vec![0]);
    while let Some(pc) = rest.pop() {
        if pc >= code.len() || std::mem::replace(&mut seen[pc], true) {
            continue;
        }
        let (on, to) = match code[pc] {
            Op::Return => return true,
            Op::Jump(t) => (false, Some(t)),
            Op::JumpIfFalse(t) | Op::JumpIfTrue(t) | Op::JumpUnless(_, t) | Op::JumpUnlessI(_, _, t) => (true, Some(t)),
            Op::Pop
            | Op::Undef
            | Op::Null
            | Op::True
            | Op::False
            | Op::Int(_)
            | Op::Const(_)
            | Op::This
            | Op::GetLocal(_)
            | Op::GetLocal2(..)
            | Op::SetLocal(_)
            | Op::GetUpval(_)
            | Op::GetUpvalChk(..)
            | Op::SetUpval(_)
            | Op::ScopeGet(..)
            | Op::GetProp(..)
            | Op::GetPropLocal(..)
            | Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Lt
            | Op::Le
            | Op::Gt
            | Op::Ge
            | Op::StrictEq
            | Op::StrictNe
            | Op::AddI(_)
            | Op::SubI(_)
            | Op::MulI(_)
            | Op::Inc
            | Op::Dec
            | Op::ToNumber
            | Op::ToNumeric
            | Op::ArithLocals(..)
            | Op::Not => (true, None),
            _ => (false, None),
        };
        rest.extend(on.then_some(pc + 1));
        rest.extend(to.map(|t| t as usize).filter(|t| *t > pc));
    }
    false
}

/// Why the loop ended.
pub(super) enum Stop {
    /// The instruction at the innermost frame's `pc` is not for it, or that frame runs no bytecode.
    Other,
    /// A call pushed a frame that parked the run.
    Parked,
}

/// The functions that ran lately in a run, and which goes next to make room.
#[derive(Default)]
pub(super) struct Protos {
    kept: [Option<Arc<FuncProto>>; 8],
    next: usize,
    /// Where the last one was: a caller is where the function it called came from.
    last: usize,
}

impl Protos {
    /// Makes `func` the function of the frame that goes on.
    #[inline(always)]
    pub(super) fn switch(&mut self, func: &mut Option<Arc<FuncProto>>, to: &Arc<FuncProto>) {
        let is = |f: &Option<Arc<FuncProto>>| f.as_ref().is_some_and(|f| Arc::ptr_eq(f, to));
        if is(func) {
            return;
        }
        if !is(&self.kept[self.last]) {
            let Some(at) = self.kept.iter().position(is) else {
                let old = func.replace(to.clone());
                self.kept[self.next] = old;
                self.last = self.next;
                self.next = (self.next + 1) % self.kept.len();
                return;
            };
            self.last = at;
        }
        std::mem::swap(func, &mut self.kept[self.last]);
    }
}

/// Whether a value counts as true, unless that takes more than a look at it.
#[inline(always)]
fn truth(v: Slot) -> Option<bool> {
    if v.is_num() {
        let x = v.f();
        return Some(x != 0.0 && !x.is_nan());
    }
    match v {
        Slot::TRUE => Some(true),
        Slot::FALSE | Slot::UNDEF | Slot::NULL => Some(false),
        v => v.obj().map(|_| true),
    }
}

#[inline(always)]
fn text_truth(atoms: &Strings, v: Slot) -> Option<bool> {
    match v.str_id() {
        Some(s) => Some(atoms.byte_len(s) != 0),
        None => truth(v),
    }
}

fn is_host(heap: &Heap, v: Slot) -> bool {
    v.obj().is_some_and(|id| matches!(heap[id as usize].kind, Kind::HostObject(_)))
}

/// Whether two values are the same by `===`. A host object may equal another, and labels are looked at elsewhere.
#[inline(always)]
fn same(heap: &Heap, atoms: &Strings, a: Slot, b: Slot) -> Option<bool> {
    if a.is_num() && b.is_num() {
        return Some(a.f() == b.f());
    }
    if a.is_lbl() || b.is_lbl() {
        return None;
    }
    if a == b {
        return Some(true);
    }
    if let (Some(x), Some(y)) = (a.str_id(), b.str_id()) {
        return Some(atoms.byte_len(x) == atoms.byte_len(y) && atoms.bytes(x) == atoms.bytes(y));
    }
    if a.obj().is_some() && is_host(heap, b) {
        return None;
    }
    Some(false)
}

/// `==` with null or undefined, or of two numbers or strings.
#[inline(always)]
fn alike(heap: &Heap, atoms: &Strings, a: Slot, b: Slot) -> Option<bool> {
    if a.is_nullish() || b.is_nullish() {
        let other = if a.is_nullish() { b } else { a };
        return (!other.is_lbl() && !is_host(heap, other)).then(|| other.is_nullish());
    }
    if a.is_num() && b.is_num() || a.is_str() && b.is_str() {
        return same(heap, atoms, a, b);
    }
    None
}

/// The value of `key` in a record of its own, where the last one read here had it.
#[inline(always)]
fn own_at(
    heap: &Heap,
    shapes: &ShapeTable,
    global: Id,
    id: Id,
    key: Atom,
    ic: &AtomicU32,
) -> Option<Slot> {
    let o = &heap[id as usize];
    if !matches!(o.kind, Kind::Ordinary) || id == global {
        return None;
    }
    let (shape, values) = o.props.shaped_parts()?;
    if shape.is_empty() {
        return None;
    }
    let at = ic.load(Relaxed) as usize;
    if shapes.get(shape).key_at(at) != Some(key) {
        return None;
    }
    values.get(at).copied()
}

/// The value of `key` that an object keeps at `at`, if it is there and no accessor.
#[inline(always)]
fn plain_at(shapes: &ShapeTable, o: &Obj, key: Atom, at: u32) -> Option<Slot> {
    let at = at as usize;
    let (k, flags, v) = if let Some(p) = o.props.listed().get(at) {
        (p.key, p.flags, p.slot())
    } else if let Props::Inline1 { value, key, flags } = &o.props {
        (*key, *flags, *value)
    } else {
        let (shape, values) = o.props.shaped_parts().filter(|(shape, _)| !shape.is_empty())?;
        let (k, flags) = shapes.get(shape).slot_at(at)?;
        (k, flags, *values.get(at)?)
    };
    (k == key && flags & (ACCESSOR | PENDING_STACK) == 0 && !v.is_uninit()).then_some(v)
}

/// The functions that are an instruction or two.
#[inline(always)]
fn of_number(fast: FastMath, x: f64) -> Option<Slot> {
    Some(Slot::num(match fast {
        FastMath::Floor => x.floor(),
        FastMath::Ceil => x.ceil(),
        FastMath::Round => crate::builtins::string::math_round(x),
        FastMath::Abs => x.abs(),
        FastMath::Sqrt => x.sqrt(),
        FastMath::IsFinite => return Some(Slot::bool(x.is_finite())),
        FastMath::IsNaN => return Some(Slot::bool(x.is_nan())),
        _ => return None,
    }))
}

#[inline(always)]
fn of_numbers(fast: FastMath, x: f64, y: f64) -> Option<Slot> {
    Some(Slot::num(match fast {
        FastMath::Min => crate::builtins::string::math_min2(x, y),
        FastMath::Max => crate::builtins::string::math_max2(x, y),
        _ => return None,
    }))
}

impl Vm {
    /// A property as an instruction reads it.
    #[inline(always)]
    fn read_known(&mut self, func: &FuncProto, slot: usize, o: Slot, key: Atom) -> Option<Slot> {
        let ic = &func.ic_slots()[slot];
        match o.obj() {
            Some(id) => {
                let own = own_at(&self.heap, &self.shapes, self.realm.global_this, id, key, ic);
                if own.is_some() {
                    return own;
                }
                // The length of an array, in most loops.
                if key == self.names.length
                    && let o = &self.heap[id as usize]
                    && let Kind::Array(items) = &o.kind
                    && o.flags & SPARSE == 0
                {
                    return Some(Slot::index(items.len()));
                }
                cold_path();
                self.read_other(ic, id, key)
            }
            None if o.is_str() && key == self.names.length => {
                Some(Slot::index(self.atoms.len16(o.payload())))
            }
            None => None,
        }
    }

    #[inline(never)]
    fn read_other(&mut self, ic: &AtomicU32, id: Id, key: Atom) -> Option<Slot> {
        if let Kind::HostObject(o) = self.heap[id as usize].kind
            && let Some(v) = self.scope_values.answer(o, key)
        {
            return if !v.is_uninit() {
                Some(v)
            } else if key != self.names.stack {
                // A method of its class, mostly.
                self.ic_read_own(ic, id, key)
            } else {
                None
            };
        }
        self.ic_read_at(ic, id, key)
    }

    /// A property of an object of the host. `None` for what is no such object, or has none of the name.
    #[inline(never)]
    fn read_host(&mut self, o: Slot, key: Atom) -> Result<Option<Slot>, Value> {
        match o.obj().map(|id| &self.heap[id as usize].kind) {
            Some(&Kind::HostObject(obj)) => self.host_get(obj, key),
            _ => Ok(None),
        }
    }

    /// What such an object has at an index.
    #[inline(never)]
    fn read_host_at(&mut self, o: Slot, k: f64) -> Result<Option<Slot>, Value> {
        match (o.obj().map(|id| &self.heap[id as usize].kind), fast_index(k)) {
            (Some(&Kind::HostObject(obj)), Some(i)) => {
                let v = match self.host_index(obj, i as u32)? {
                    Some(v) => v,
                    // The host isn't asked again for what it lacks.
                    None => {
                        let key = self.key_of(&Value::Num(k))?;
                        self.get_obj(o.payload(), key)
                    }
                };
                Ok(Some(Slot::pack(v)))
            }
            _ => Ok(None),
        }
    }

    /// Writes one. `None` for what the whole loop has to do.
    #[inline(never)]
    fn write_host(&mut self, o: Slot, key: Atom, v: Slot) -> Result<Option<()>, Value> {
        let Some(id) = o.obj().filter(|_| !v.is_lbl()) else {
            return Ok(None);
        };
        let object = &self.heap[id as usize];
        if let Kind::HostObject(obj) = object.kind
            && object.flags & (FROZEN | NON_EXTENSIBLE) == 0
            // An object is looked through first where it mustn't get into itself.
            && (v.obj().is_none() || self.live.is_some())
            // What a program put on the object itself may take it, or call a setter.
            && !obj.callable
            && object.props.is_empty()
            && !self.atoms.is_symbol(key)
        {
            self.host_set(obj, key, v)?;
            return Ok(Some(()));
        }
        Ok(None)
    }

    /// Takes the value on the stack for a name of a scope. Not one that has a label.
    #[inline(never)]
    fn write_scope_top(&mut self, base: usize, unit: u32, slot: u32) -> Result<bool, Value> {
        let Some(&v) = self.stack.last().filter(|v| !v.is_lbl()) else { return Ok(false) };
        let scope = self.closure_scope(base);
        self.write_scope(unit, scope, slot, v.get())?;
        self.stack.pop();
        Ok(true)
    }

    /// A method as an instruction reads it, of an object or a primitive.
    #[inline(always)]
    fn method_known(&mut self, ic: &AtomicU32, o: Slot, key: Atom) -> Option<Slot> {
        if let Some(id) = o.obj()
            && id != self.realm.global_this
        {
            let of = &self.heap[id as usize];
            match of.kind {
                Kind::Ordinary => {
                    let known = plain_at(&self.shapes, of, key, ic.load(Relaxed));
                    if known.is_some() {
                        return known;
                    }
                }
                Kind::HostObject(_) => return self.read_other(ic, id, key),
                _ => {}
            }
        }
        cold_path();
        self.method_other(ic, o, key)
    }

    #[inline(never)]
    fn method_other(&mut self, ic: &AtomicU32, o: Slot, key: Atom) -> Option<Slot> {
        let at = ic.load(Relaxed);
        let id = match o {
            o if o.obj().is_some() => {
                let known = self.method_above(o.payload(), key, at);
                if known.is_some() {
                    return known;
                }
                return self.read_other(ic, o.payload(), key);
            }
            o if o.is_str() && key != self.names.length && self.atoms.index(key).is_none() => {
                self.realm.string_proto
            }
            o if o.is_num() => self.realm.number_proto,
            Slot::TRUE | Slot::FALSE => self.realm.boolean_proto,
            _ => return None,
        };
        let known = plain_at(&self.shapes, &self.heap[id as usize], key, at);
        if known.is_some() {
            return known;
        }
        self.read_other(ic, id, key)
    }

    /// A method of a built-in object that has no property of its own, where its prototype had the last one read here.
    #[inline(always)]
    fn method_above(&self, id: Id, key: Atom, at: u32) -> Option<Slot> {
        let o = &self.heap[id as usize];
        if at & PROTO_HINT_BIT == 0 || !matches!(o.props, Props::Empty) {
            return None;
        }
        match o.kind {
            Kind::Array(_) if key != self.names.length && self.atoms.index(key).is_none() => {}
            Kind::Map(_) | Kind::Set(_) if key != self.names.size => {}
            Kind::WeakMap(_) | Kind::WeakSet(_) | Kind::Date(_) => {}
            _ => return None,
        }
        let above = &self.heap[o.proto()? as usize];
        if !matches!(above.kind, Kind::Ordinary | Kind::Array(_)) {
            return None;
        }
        plain_at(&self.shapes, above, key, at & HINT_MASK)
    }

    /// The next element of an array walked by its own iterator, `Uninit` after the last one.
    #[inline(never)]
    fn next_item(&mut self, id: Id) -> Option<Slot> {
        let (target, pos) = match self.heap[id as usize].kind {
            Kind::ArrayIter { target, pos, kind: IterKind::Values } => (target, pos),
            Kind::ListIter { .. } => return self.next_name(id),
            _ => return None,
        };
        let o = &self.heap[target as usize];
        let Kind::Array(items) = &o.kind else { return None };
        if self.heap.marking || o.flags & SPARSE != 0 {
            return None;
        }
        let v = items.get(pos as usize).copied();
        if v.is_some_and(|v| v.is_uninit()) {
            return None;
        }
        if let Kind::ArrayIter { pos, .. } = &mut self.heap[id as usize].kind {
            *pos = if v.is_some() { pos.saturating_add(1) } else { u32::MAX };
        }
        Some(v.unwrap_or(Slot::UNINIT))
    }

    /// The next name of a `for`-`in` over a record that still has it.
    fn next_name(&mut self, id: Id) -> Option<Slot> {
        let o = &self.heap[id as usize];
        let Kind::ListIter { items, pos } = &o.kind else { return None };
        let Some(&key) = items.get(*pos as usize) else {
            return Some(Slot::UNINIT);
        };
        let (Value::Str(name), Some(Value::Obj(of))) =
            (key, o.props.get(self.names.prototype, &self.shapes))
        else {
            return None;
        };
        let name = self.atoms.intern_id(name);
        let of = &self.heap[of as usize];
        if self.heap.marking
            || !matches!(of.kind, Kind::Ordinary)
            || of.props.find(name, &self.shapes).is_none()
        {
            return None;
        }
        if let Kind::ListIter { pos, .. } = &mut self.heap[id as usize].kind {
            *pos += 1;
        }
        Some(Slot::pack(key))
    }

    /// A comparison or arithmetic of two values that aren't both numbers.
    #[inline(never)]
    fn compared(&mut self, op: Arith, a: Slot, b: Slot, plain: &mut bool) -> Option<Slot> {
        if a.obj().is_some() && matches!(op, Arith::Lt | Arith::Le | Arith::Gt | Arith::Ge) {
            return self.times_here(op, a, b, plain);
        }
        match op {
            Arith::StrictEq => same(&self.heap, &self.atoms, a, b).map(Slot::bool),
            Arith::StrictNe => same(&self.heap, &self.atoms, a, b).map(|r| Slot::bool(!r)),
            Arith::Add => self.joined(a, b),
            op if a.is_str() && b.is_str() => {
                let order = self.atoms.sref(a.payload()).cmp16(self.atoms.sref(b.payload()));
                Some(Slot::bool(match op {
                    Arith::Lt => order.is_lt(),
                    Arith::Le => order.is_le(),
                    Arith::Gt => order.is_gt(),
                    Arith::Ge => order.is_ge(),
                    _ => return None,
                }))
            }
            op => self.times(op, a, b, plain),
        }
    }

    /// `+` of strings, or of one and a number.
    #[inline(never)]
    fn joined(&mut self, a: Slot, b: Slot) -> Option<Slot> {
        if !(a.is_str() && (b.is_str() || b.is_num()) || a.is_num() && b.is_str()) {
            return None;
        }
        for v in [a, b] {
            if v.is_str() {
                self.atoms.clear_builder(v.payload());
            }
        }
        self.add(a.get(), b.get()).ok().map(Slot::pack)
    }

    /// `+=` on a local that holds a string, which grows in place while only the local has it.
    #[inline(never)]
    fn grown(&mut self, a: Slot, b: Slot) -> Option<Slot> {
        if a.is_str() && b.is_str() && a != b && self.atoms.is_builder(a.payload()) {
            let long = self.atoms.byte_len(a.payload()) + self.atoms.byte_len(b.payload());
            if long > crate::ops::MAX_STRING_LEN {
                return None;
            }
            self.atoms.push_in_place(a.payload(), b.payload());
            return Some(a);
        }
        let v = self.joined(a, b)?;
        self.atoms.set_builder(v.payload());
        Some(v)
    }

    /// An element that isn't in an array: of a typed array, or one that neither the array nor what it inherits from
    /// has.
    #[inline(never)]
    fn element_beyond(&mut self, id: Id, i: usize) -> Option<Slot> {
        let o = &self.heap[id as usize];
        if let Kind::Bytes(b) = &o.kind
            && let Some(x) = b.usual_num(self, i)
        {
            return Some(Slot::num(x));
        }
        match &o.kind {
            Kind::Bytes(b) if b.elem.has_elements() && !b.elem.is_big() => {
                Some(b.num(self, i).map_or(Slot::UNDEF, Slot::num))
            }
            Kind::Array(_) if o.flags & (SPARSE | ACCESSORS) == 0 => {
                self.elements_plain(id).then_some(Slot::UNDEF)
            }
            _ => None,
        }
    }

    /// Writes an element of a typed array.
    #[inline(never)]
    fn set_number(&mut self, id: Id, i: usize, v: Slot) -> bool {
        let Kind::Bytes(b) = &self.heap[id as usize].kind else {
            return false;
        };
        if !b.elem.has_elements() || b.elem.is_big() || !v.is_num() {
            return false;
        }
        let b = **b;
        b.set_num(self, i, v.f());
        true
    }

    /// An iterator over an array nothing changed the iteration of.
    #[inline(never)]
    fn walk(&mut self, v: Slot) -> Option<Id> {
        let target = v.obj()?;
        if !matches!(self.heap[target as usize].kind, Kind::Array(_)) || !self.array_walked(target)
        {
            return None;
        }
        let it = Kind::ArrayIter { target, pos: 0, kind: IterKind::Values };
        Some(self.alloc(Obj::new(Some(self.realm.iter_proto), it)))
    }

    /// Whether closing an iterator does nothing.
    fn closes_quietly(&self, it: Slot) -> bool {
        match it.obj() {
            Some(id) => matches!(self.heap[id as usize].kind, Kind::ArrayIter { .. }),
            None => !it.is_lbl(),
        }
    }

    /// The innermost frame ran a built-in's callback that returned `r`: sets its receiver and parameters to those of
    /// the callback's next call, if it is one of the usual ones.
    #[inline(never)]
    fn called_again(&mut self, func: &FuncProto, r: Slot) -> bool {
        let [.., caller, f] = &self.frames[..] else {
            return false;
        };
        let FrameKind::Native(op, _) = caller.kind else {
            return false;
        };
        if !matches!(op, NativeOp::ArrayEach | NativeOp::SortWith | NativeOp::ArrayReduce) {
            return false;
        }
        let (argc, params) = (call_arguments(op), func.nparams as usize);
        // One unit for the built-in's step, one for the call.
        if self.budget.get() <= 2 || self.suspend_wanted || func.needs_extra && argc > params {
            return false;
        }
        // One made by `bind` has arguments and a receiver of its own, and runs the same function.
        const CALLBACK: usize = 0;
        let callback = self.stack[caller.base + CALLBACK].obj();
        let is_plain = |id: Id| matches!(&self.heap[id as usize].kind, Kind::Closure(c) if Arc::ptr_eq(&c.proto, &f.func));
        if !callback.is_some_and(is_plain) {
            return false;
        }
        let (base, handlers) = (f.base, f.hbase as usize);
        let Some((this, args)) = next_call(self, op, caller.base, r) else {
            return false;
        };
        *self.budget.get_mut() -= 2;
        self.handlers.truncate(handlers);
        if !func.is_arrow {
            self.stack[base - 1] = this;
        }
        let locals = &mut self.stack[base..base + func.nlocals as usize];
        // Few, mostly: no call for them.
        for local in &mut *locals {
            *local = Slot::UNDEF;
        }
        for (local, arg) in locals[..params].iter_mut().zip(&args[..argc]) {
            *local = *arg;
        }
        true
    }

    /// A date's time, or a number, and how many of the two were dates.
    #[inline(always)]
    fn time_or_number(&self, v: Slot) -> Option<(f64, i32)> {
        if v.is_num() {
            return Some((v.f(), 0));
        }
        let o = &self.heap[v.obj()? as usize];
        let Kind::Date(t) = o.kind else { return None };
        (o.props.is_empty() && o.proto() == Some(self.realm.std.date)).then_some((t, 1))
    }

    /// The result of an operator on dates that convert as they came (see `Vm::date_op`).
    #[inline(never)]
    fn times(&mut self, op: Arith, a: Slot, b: Slot, plain: &mut bool) -> Option<Slot> {
        self.times_here(op, a, b, plain)
    }

    #[inline(always)]
    fn times_here(&mut self, op: Arith, a: Slot, b: Slot, plain: &mut bool) -> Option<Slot> {
        if matches!(op, Arith::Add | Arith::StrictEq | Arith::StrictNe) {
            return None;
        }
        let ((x, n), (y, m)) = (self.time_or_number(a)?, self.time_or_number(b)?);
        if n + m == 0 || self.budget.get() <= n + m {
            return None;
        }
        if !*plain {
            *plain = self.dates_are_plain();
        }
        if !*plain {
            return None;
        }
        *self.budget.get_mut() -= n + m;
        self.host.meter.fuel += n + m;
        Some(arith_num(op, x, y))
    }

    /// The property a string names, of an object that keeps its properties like a record.
    #[inline(never)]
    fn read_named(&mut self, id: Id, s: Slot) -> Option<Slot> {
        if is_host(&self.heap, Slot::pack(Value::Obj(id))) {
            return None;
        }
        let key = self.atoms.intern_id(s.payload());
        self.read_plain(id, key)
    }

    #[inline(never)]
    fn read_plain(&mut self, id: Id, key: Atom) -> Option<Slot> {
        if !matches!(
            self.heap[id as usize].kind,
            Kind::Ordinary | Kind::Array(_) | Kind::Closure(_)
        ) {
            return None;
        }
        if key == self.names.length || key == self.names.stack {
            return None;
        }
        self.ic_read_at(&AtomicU32::new(0), id, key)
    }

    #[inline(never)]
    fn write_named(&mut self, id: Id, s: Slot, v: Slot) -> bool {
        if !matches!(self.heap[id as usize].kind, Kind::Ordinary) {
            return false;
        }
        let key = self.atoms.intern_id(s.payload());
        self.write_data(&AtomicU32::new(0), id, key, v)
    }

    /// Writes a number, a text or the like into a property of a record that is where the last one written here was.
    #[inline(always)]
    fn write_known(&mut self, ic: &AtomicU32, id: Id, key: Atom, v: Slot) -> bool {
        let o = &self.heap[id as usize];
        let at = ic.load(Relaxed) as usize;
        if v.obj().is_some()
            || v.is_lbl()
            || v.is_uninit()
            || !matches!(o.kind, Kind::Ordinary)
            || o.flags & (FROZEN | SPARSE) != 0
            || !o.props.shaped_parts().is_some_and(|(shape, _)| {
                !shape.is_empty()
                    && matches!(self.shapes.get(shape).slot_at(at), Some((k, flags)) if k == key && flags & WRITABLE != 0)
            })
        {
            return false;
        }
        self.guard(id, key);
        let Some((_, values)) = self.heap[id as usize].props.shaped_parts_mut() else {
            return false;
        };
        let Some(known) = values.get_mut(at) else {
            return false;
        };
        *known = v;
        true
    }

    /// Writes a property of a record: one it has, or a new one that no prototype has a say in.
    #[inline(never)]
    fn write_data(&mut self, ic: &AtomicU32, id: Id, key: Atom, v: Slot) -> bool {
        let holds = v.obj().is_some();
        // Without a live session an object in an object may close a circle, which is an error.
        if v.is_lbl() || v.is_uninit() || holds && self.live.is_none() {
            return false;
        }
        if holds {
            self.heap.mark_contained_slot(v);
        }
        self.ic_write_at(ic, id, key, v) || self.add_data(id, key, v)
    }

    fn add_data(&mut self, id: Id, key: Atom, v: Slot) -> bool {
        let o = &self.heap[id as usize];
        if !matches!(o.kind, Kind::Ordinary)
            || o.flags != 0
            || id == self.realm.global_this
            || id == self.realm.iter_proto
            || o.props.find(key, &self.shapes).is_some()
        {
            return false;
        }
        let mut above = o.proto();
        let mut links = 0;
        while let Some(p) = above {
            let p = &self.heap[p as usize];
            // As in `ic_read`: the built-in objects have no key the program made up.
            let lacks = matches!(p.props, Props::Shared(_))
                && self.atoms.base_atoms > 0
                && key >= self.atoms.base_atoms
                || p.props.find(key, &self.shapes).is_none();
            if !matches!(p.kind, Kind::Ordinary) || !lacks {
                return false;
            }
            above = self.climb(&mut links, p.proto());
        }
        self.heap[id as usize].props.add_slot(key, v, &mut self.shapes);
        true
    }

    /// The place of the innermost frame, and how many locals and operands it has on a stack that ends with them; `None`
    /// if it runs no bytecode. Makes room on the stack.
    #[inline(always)]
    fn innermost(&mut self) -> Option<(usize, usize)> {
        let fi = self.frames.len() - 1;
        let f = &self.frames[fi];
        if matches!(f.kind, FrameKind::Native(..)) {
            return None;
        }
        let sp = self.stack.len() - f.base;
        make_room(&mut self.stack);
        Some((fi, sp))
    }

    /// Calls the closure `id`, which is at `fpos` with its receiver and `argc` arguments above it, if it runs as it is
    /// called: pushes its frame as `push_closure_frame` does, on a stack that may be longer than the operands. Gives
    /// how many locals it has. The calling frame `fi` is to go on at `pc`.
    #[inline(never)]
    fn call_plain(
        &mut self,
        id: Id,
        fi: usize,
        pc: usize,
        fpos: usize,
        argc: usize,
    ) -> Option<usize> {
        // What is refused is marked as rare: the compiler takes the rest for rare otherwise, after so many questions.
        let Kind::Closure(c) = &self.heap[id as usize].kind else {
            cold_path();
            return None;
        };
        let (proto, params) = (&*c.proto, c.proto.nparams as usize);
        if proto.needs_extra && argc > params
            || self.budget.get() <= 1
            || self.frames.len() >= MAX_DEPTH
        {
            cold_path();
            return None;
        }
        let mut frame = match self.spare_frames.pop_if(|f| Arc::ptr_eq(&f.func, &c.proto)) {
            Some(frame) => frame,
            None => {
                cold_path();
                let mut frame = spare_frame(&mut self.spare_frames, &c.proto)?;
                if !Arc::ptr_eq(&frame.func, &c.proto) {
                    frame.func = c.proto.clone();
                }
                frame
            }
        };
        self.frames[fi].pc = pc;
        *self.budget.get_mut() -= 1;
        let (base, locals) = (fpos + 2, proto.nlocals as usize);
        if self.stack.len() < base + locals + ROOM {
            cold_path();
            self.stack.resize(base + locals + ROOM, Slot::UNDEF);
        }
        let called = &mut self.stack[fpos + 1..base + locals];
        if proto.is_arrow {
            called[0] = c.this;
        }
        // Few, mostly: no call for them.
        for local in &mut called[1 + argc.min(params)..] {
            *local = Slot::UNDEF;
        }
        if !Arc::ptr_eq(&frame.upvals, &c.upvals)
            && !(frame.upvals.is_empty() && c.upvals.is_empty())
        {
            frame.upvals = c.upvals.clone();
        }
        frame.pc = 0;
        frame.base = base;
        frame.hbase = self.handlers.len() as u32;
        frame.argc = argc as u32;
        frame.kind = FrameKind::Normal;
        frame.is_base = false;
        frame.yield_pc = NO_YIELD;
        self.frames.push(frame);
        Some(locals)
    }

    /// The same for one that may come to its end without a frame ([`FuncProto::framed`]): then its result is where the
    /// function was. Gets its frame where it first needs one. A result has to fit `result`.
    #[inline(never)]
    fn call_light(
        &mut self,
        id: Id,
        fi: usize,
        pc: usize,
        fpos: usize,
        argc: usize,
        result: Option<Fit>,
    ) -> Option<Call> {
        let Kind::Closure(c) = &self.heap[id as usize].kind else {
            cold_path();
            return None;
        };
        let (proto, params) = (&*c.proto, c.proto.nparams as usize);
        if proto.needs_extra && argc > params
            || self.budget.get() <= 1
            || self.frames.len() >= MAX_DEPTH
        {
            cold_path();
            return None;
        }
        *self.budget.get_mut() -= 1;
        let (base, locals) = (fpos + 2, proto.nlocals as usize);
        if self.stack.len() < base + locals + ROOM {
            cold_path();
            self.stack.resize(base + locals + ROOM, Slot::UNDEF);
        }
        let called = &mut self.stack[fpos + 1..base + locals];
        if proto.is_arrow {
            called[0] = c.this;
        }
        // Few, mostly: no call for them.
        for local in &mut called[1 + argc.min(params)..] {
            *local = Slot::UNDEF;
        }
        let (at, sp) = match self.run_light(id, base, locals, result) {
            Light::Returned(v) => {
                self.stack[fpos] = v;
                return Some(Call::Done);
            }
            Light::Stopped { pc, sp } => (pc, sp),
        };
        let Kind::Closure(c) = &self.heap[id as usize].kind else {
            return None;
        };
        let (func, upvals) = (&c.proto, &c.upvals);
        let mut frame = match self.spare_frames.pop_if(|f| Arc::ptr_eq(&f.func, func)) {
            Some(frame) => frame,
            None => {
                cold_path();
                let mut frame = spare_frame(&mut self.spare_frames, func)
                    .unwrap_or_else(|| new_frame(func, upvals));
                if !Arc::ptr_eq(&frame.func, func) {
                    frame.func = func.clone();
                }
                frame
            }
        };
        if !Arc::ptr_eq(&frame.upvals, upvals) && !(frame.upvals.is_empty() && upvals.is_empty())
        {
            frame.upvals = upvals.clone();
        }
        self.frames[fi].pc = pc;
        frame.pc = at;
        frame.base = base;
        frame.hbase = self.handlers.len() as u32;
        frame.argc = argc as u32;
        frame.kind = FrameKind::Normal;
        frame.is_base = false;
        frame.yield_pc = NO_YIELD;
        self.frames.push(frame);
        Some(Call::Runs(sp))
    }

    /// Calls the closure `id` the one way or the other.
    #[inline(always)]
    fn call_closure(
        &mut self,
        id: Id,
        fi: usize,
        pc: usize,
        fpos: usize,
        argc: usize,
        result: Option<Fit>,
    ) -> Option<Call> {
        let Kind::Closure(c) = &self.heap[id as usize].kind else {
            return None;
        };
        match c.proto.how() {
            How::Framed => self.call_plain(id, fi, pc, fpos, argc).map(Call::Runs),
            How::Light => self.call_light(id, fi, pc, fpos, argc, result),
            How::Apart => None,
        }
    }

    /// The same for a function with types that take the arguments as they are.
    #[inline(never)]
    fn call_typed_plain(
        &mut self,
        id: Id,
        target: &Target,
        fi: usize,
        pc: usize,
        fpos: usize,
        argc: usize,
    ) -> Option<Call> {
        if !self.takes_as_is(id, target, fpos + 2..fpos + 2 + argc) {
            return None;
        }
        let called = (self.stack[fpos], self.stack[fpos + 1]);
        (self.stack[fpos], self.stack[fpos + 1]) = (Slot::pack(Value::Obj(target.callee)), target.this);
        let result = target.types.at(0);
        let call = self.call_closure(target.callee, fi, pc, fpos, argc, result);
        match (&call, result) {
            (None, _) => (self.stack[fpos], self.stack[fpos + 1]) = called,
            (Some(Call::Runs(_)), Some(result)) => self.frames[fi + 1].kind = FrameKind::Typed(id, result),
            _ => {}
        }
        call
    }

    /// Runs the closure `id` as far as it goes without a frame: each instruction here does what it does in the loop
    /// below, can't throw, calls nothing and makes nothing. Most short functions come to their end like that.
    #[inline(always)]
    fn run_light(&mut self, id: Id, base: usize, locals: usize, result: Option<Fit>) -> Light {
        let Kind::Closure(c) = &self.heap[id as usize].kind else {
            return Light::Stopped { pc: 0, sp: locals };
        };
        let (func, code) = (&*c.proto, &c.proto.code[..]);
        let this = self.stack[base - 1];
        let st = &mut self.stack[base..base + locals + ROOM];
        let (mut pc, mut sp) = (0, locals);
        macro_rules! put {
            ($v:expr) => {{
                let v = $v;
                if let Some(top) = st.get_mut(sp) {
                    *top = v;
                    sp += 1;
                    continue;
                }
            }};
        }
        macro_rules! local {
            ($i:expr) => {{
                let v = st[$i as usize];
                if v.is_str() {
                    self.atoms.clear_builder(v.payload());
                }
                v
            }};
        }
        macro_rules! numbers {
            ($x:ident, $y:ident => $r:expr) => {{
                let (a, b) = (st[sp - 2], st[sp - 1]);
                if a.is_num() && b.is_num() {
                    let ($x, $y) = (a.f(), b.f());
                    st[sp - 2] = $r;
                    sp -= 1;
                    continue;
                }
            }};
        }
        macro_rules! number {
            ($x:ident => $r:expr) => {{
                let a = st[sp - 1];
                if a.is_num() {
                    let $x = a.f();
                    st[sp - 1] = $r;
                    continue;
                }
            }};
        }
        // What an object has itself, and what the host said of its own.
        macro_rules! read {
            ($o:expr, $slot:expr, $key:expr) => {
                $o.obj().and_then(|id| {
                    let (o, ic) = (&self.heap[id as usize], &func.ic_slots()[$slot as usize]);
                    match o.kind {
                        Kind::Ordinary if id != self.realm.global_this => {
                            plain_at(&self.shapes, o, $key, ic.load(Relaxed))
                        }
                        Kind::HostObject(host) => self
                            .scope_values
                            .answer(host, $key)
                            .filter(|v| !v.is_uninit()),
                        _ => None,
                    }
                })
            };
        }
        // Only on: a jump back is a place to stop at.
        macro_rules! branch {
            ($r:expr, $t:expr) => {{
                if !$r {
                    pc = $t as usize;
                }
                continue;
            }};
        }
        loop {
            let Some(op) = code.get(pc) else {
                return Light::Stopped { pc, sp };
            };
            pc += 1;
            match *op {
                Op::Pop => {
                    sp -= 1;
                    continue;
                }
                Op::Undef => put!(Slot::UNDEF),
                Op::Null => put!(Slot::NULL),
                Op::True => put!(Slot::TRUE),
                Op::False => put!(Slot::FALSE),
                Op::Int(i) => put!(Slot::finite(i as f64)),
                Op::Const(i) => put!(self.consts[i as usize]),
                Op::This => put!(this),
                Op::GetLocal(i) => put!(local!(i)),
                Op::GetLocal2(a, b) => {
                    if sp + 2 <= st.len() {
                        st[sp] = local!(a);
                        st[sp + 1] = local!(b);
                        sp += 2;
                        continue;
                    }
                }
                Op::SetLocal(i) => {
                    sp -= 1;
                    st[i as usize] = st[sp];
                    continue;
                }
                Op::GetUpval(i) => put!(self.cells[c.upvals[i as usize] as usize]),
                Op::GetUpvalChk(i, _) => {
                    let v = self.cells[c.upvals[i as usize] as usize];
                    if !v.is_uninit() {
                        put!(v);
                    }
                }
                Op::SetUpval(i) => {
                    if !self.heap.marking {
                        sp -= 1;
                        self.cells[c.upvals[i as usize] as usize] = st[sp];
                        continue;
                    }
                }
                Op::ScopeGet(slot, unit) => {
                    if let Some(v) = self.scope_values.get(unit, c.scope, slot) {
                        put!(v);
                    }
                }
                Op::GetProp(a, slot) => {
                    if let Some(v) = read!(st[sp - 1], slot, a) {
                        st[sp - 1] = v;
                        continue;
                    }
                }
                Op::GetPropLocal(packed, a) => {
                    if let Some(v) = read!(st[(packed & 0xffff) as usize], packed >> 16, a) {
                        put!(v);
                    }
                }
                Op::Add => numbers!(x, y => Slot::num(x + y)),
                Op::Sub => numbers!(x, y => Slot::num(x - y)),
                Op::Mul => numbers!(x, y => Slot::num(x * y)),
                Op::Lt => numbers!(x, y => Slot::bool(x < y)),
                Op::Le => numbers!(x, y => Slot::bool(x <= y)),
                Op::Gt => numbers!(x, y => Slot::bool(x > y)),
                Op::Ge => numbers!(x, y => Slot::bool(x >= y)),
                Op::StrictEq => numbers!(x, y => Slot::bool(x == y)),
                Op::StrictNe => numbers!(x, y => Slot::bool(x != y)),
                Op::AddI(k) => number!(x => Slot::num(x + f64::from(k))),
                Op::SubI(k) => number!(x => Slot::num(x - f64::from(k))),
                Op::MulI(k) => number!(x => Slot::num(x * f64::from(k))),
                Op::Inc => number!(x => Slot::num(x + 1.0)),
                Op::Dec => number!(x => Slot::num(x - 1.0)),
                Op::ToNumber | Op::ToNumeric => number!(x => Slot::num(x)),
                Op::ArithLocals(op, a, b) => {
                    let (a, b) = (st[a as usize], st[b as usize]);
                    if a.is_num() && b.is_num() {
                        put!(arith_num(op, a.f(), b.f()));
                    }
                }
                Op::Not => {
                    if let Some(r) = truth(st[sp - 1]) {
                        st[sp - 1] = Slot::bool(!r);
                        continue;
                    }
                }
                Op::Jump(t) if t as usize >= pc => {
                    pc = t as usize;
                    continue;
                }
                Op::JumpIfFalse(t) if t as usize >= pc => {
                    if let Some(r) = truth(st[sp - 1]) {
                        sp -= 1;
                        branch!(r, t);
                    }
                }
                Op::JumpIfTrue(t) if t as usize >= pc => {
                    if let Some(r) = truth(st[sp - 1]) {
                        sp -= 1;
                        branch!(!r, t);
                    }
                }
                Op::JumpUnless(cmp, t) if t as usize >= pc => {
                    let (a, b) = (st[sp - 2], st[sp - 1]);
                    if a.is_num() && b.is_num() {
                        sp -= 2;
                        branch!(compare(cmp, a.f(), b.f()), t);
                    }
                }
                Op::JumpUnlessI(cmp, k, t) if t as usize >= pc => {
                    let a = st[sp - 1];
                    if a.is_num() {
                        sp -= 1;
                        branch!(compare(cmp, a.f(), f64::from(k)), t);
                    }
                }
                Op::Return => {
                    let v = st[sp - 1];
                    if result.is_none_or(|result| result.takes(v)) {
                        func.framed.note(false);
                        return Light::Returned(v);
                    }
                }
                _ => {}
            }
            // While a collection marks, no answer of the host is kept and no captured variable is written here.
            if !self.heap.marking {
                func.framed.note(true);
            }
            return Light::Stopped { pc: pc - 1, sp };
        }
    }

    /// Returns `v` from the frame `fi`, which bytecode called, to the one below. Gives how many locals and operands
    /// that has then.
    #[inline(never)]
    fn return_plain(&mut self, fi: usize, v: Slot) -> usize {
        let (caller, f) = (&self.frames[fi - 1], &self.frames[fi]);
        let (at, handlers) = (f.base - 2, f.hbase as usize);
        let sp = at + 1 - caller.base;
        self.stack[at] = v;
        if self.stack.len() <= at + ROOM {
            cold_path();
            self.stack.resize(at + 1 + ROOM, Slot::UNDEF);
        }
        if self.handlers.len() > handlers {
            cold_path();
            self.handlers.truncate(handlers);
        }
        if let Some(f) = self.frames.pop() {
            self.retire_frame(f);
        }
        sp
    }

    /// Runs the innermost frame, and those it calls, as far as this loop goes. An error is one the instruction before
    /// the frame's `pc` threw.
    #[inline(never)]
    pub(super) fn run_hot(
        &mut self,
        func: &mut Option<Arc<FuncProto>>,
        others: &mut Protos,
    ) -> Result<Stop, Value> {
        // The innermost frame, and where its operands end.
        let Some((mut fi, mut sp)) = self.innermost() else {
            return Ok(Stop::Other);
        };
        'frame: loop {
            let f = &self.frames[fi];
            others.switch(func, &f.func);
            let Some(func) = func.as_deref() else {
                return Ok(Stop::Other);
            };
            let code: &[Op] = &func.code;
            let base = f.base;
            // What is left of the code: cheaper to step through than a place in it, see `pc!`.
            let Some(ahead) = code.get(f.pc..) else {
                return Ok(Stop::Other);
            };
            let mut ahead = ahead.iter();
            // The frame's locals and operands and some room, all of it readable. There is more after a call or a return
            // here, with what is left of other frames.
            let mut st = &mut self.stack[base..];
            // Whether dates still convert as they came; looked up again after anything that could change it.
            let mut plain = false;
            let mut scope = None;

            // Where the next instruction is.
            macro_rules! pc {
                () => {
                    code.len() - ahead.as_slice().len()
                };
            }
            macro_rules! jump {
                ($t:expr) => {
                    ahead = code[$t as usize..].iter()
                };
            }
            // Whether that is further on. A look at where the two are needs no count of instructions.
            macro_rules! is_ahead {
                ($t:expr) => {
                    code[$t as usize..].as_ptr() >= ahead.as_slice().as_ptr()
                };
            }
            // Goes on with the frame that something else left innermost, and the stack as long as its operands are.
            macro_rules! next_frame {
                () => {{
                    let Some(next) = self.innermost() else {
                        return Ok(Stop::Other);
                    };
                    (fi, sp) = next;
                    continue 'frame;
                }};
            }
            // Runs what needs the VM whole, and takes the frame's part of the stack up again.
            macro_rules! near {
                ($e:expr) => {{
                    let r = $e;
                    st = &mut self.stack[base..];
                    r
                }};
            }
            // Goes on in the function called, or after it where its result is at `$at`, or here if it was no call for this.
            macro_rules! called {
                ($call:expr, $at:expr) => {{
                    match $call {
                        Some(Call::Runs(filled)) => {
                            (fi, sp) = (fi + 1, filled);
                            continue 'frame;
                        }
                        done => {
                            st = &mut self.stack[base..];
                            if done.is_some() {
                                sp = $at + 1;
                                continue;
                            }
                        }
                    }
                }};
            }
            // `near!` for what calls something. The compiler is told that it is rare, so that it keeps the place in
            // the code and in the stack in registers and saves them here, not around every instruction.
            macro_rules! vm {
                ($e:expr) => {{
                    cold_path();
                    near!($e)
                }};
            }
            // The same for what looks at how long the stack is.
            macro_rules! synced {
                ($e:expr) => {{
                    cold_path();
                    self.stack.truncate(base + sp);
                    let r = $e;
                    sp = self.stack.len() - base;
                    make_room(&mut self.stack);
                    st = &mut self.stack[base..];
                    r
                }};
            }
            // An object is made, or the run is over its limit of them.
            macro_rules! made {
                ($id:expr) => {
                    if $id == Id::MAX {
                        self.stack.truncate(base + sp);
                        self.frames[fi].pc = pc!();
                        return Err(Value::Undef);
                    }
                };
            }
            macro_rules! put {
                ($v:expr) => {{
                    let v = $v;
                    if let Some(top) = st.get_mut(sp) {
                        *top = v;
                        sp += 1;
                        continue;
                    }
                }};
            }
            macro_rules! two {
                () => {
                    (st[sp - 2], st[sp - 1])
                };
            }
            // Replaces the upper two operands.
            macro_rules! put2 {
                ($v:expr) => {{
                    st[sp - 2] = $v;
                    sp -= 1;
                    continue;
                }};
            }
            macro_rules! numbers {
                ($x:ident, $y:ident => $r:expr) => {{
                    let (a, b) = two!();
                    if a.is_num() && b.is_num() {
                        let ($x, $y) = (a.f(), b.f());
                        put2!($r);
                    }
                }};
            }
            macro_rules! times {
                ($op:expr, $a:expr, $b:expr) => {
                    vm!(self.times($op, $a, $b, &mut plain))
                };
            }
            macro_rules! ordered {
                ($op:expr, $o:tt) => {{
                    numbers!(x, y => Slot::bool(x $o y));
                    let (a, b) = two!();
                    if let Some(r) = vm!(self.compared($op, a, b, &mut plain)) {
                        put2!(r);
                    }
                }};
            }
            // A string on its way out of a local is no longer the local's alone.
            macro_rules! seen {
                ($v:expr) => {{
                    let v = $v;
                    if v.is_str() {
                        self.atoms.clear_builder(v.payload());
                    }
                    v
                }};
            }
            macro_rules! local {
                ($i:expr) => {
                    st[$i as usize]
                };
            }
            // Charges a jump back, unless something waits for one.
            macro_rules! back {
                () => {{
                    let free = self.budget.get() > 1 && !self.suspend_wanted;
                    if free {
                        *self.budget.get_mut() -= 1;
                    }
                    free
                }};
            }
            macro_rules! element {
                ($arr:expr, $n:expr) => {
                    match ($arr.obj(), fast_index($n)) {
                        (Some(id), Some(i)) => match &self.heap[id as usize].kind {
                            Kind::Array(items) if i < items.len() => {
                                Some(items[i]).filter(|s| !s.is_uninit())
                            }
                            Kind::Array(_) | Kind::Bytes(_) => vm!(self.element_beyond(id, i)),
                            _ => None,
                        },
                        _ => None,
                    }
                };
            }
            // Writes an element an array has, or its next.
            macro_rules! set_element {
                ($arr:expr, $n:expr, $v:expr) => {
                    'set: {
                        let v: Slot = $v;
                        let (Some(id), Some(i)) = ($arr.obj(), fast_index($n)) else {
                            break 'set false;
                        };
                        if v.is_lbl() || v.obj().is_some() && self.live.is_none() {
                            break 'set false;
                        }
                        let o = &self.heap[id as usize];
                        let Kind::Array(items) = &o.kind else {
                            break 'set vm!(self.set_number(id, i, v));
                        };
                        if o.flags != 0 {
                            break 'set false;
                        }
                        let (n, has) = (items.len(), items.get(i).is_some_and(|v| !v.is_uninit()));
                        if has {
                            if let Kind::Array(items) = &mut self.heap[id as usize].kind {
                                items[i] = v;
                            }
                        } else if i != n || !vm!(self.array_append_slot(id, i, v)) {
                            break 'set false;
                        }
                        self.heap.mark_contained_slot(v);
                        true
                    }
                };
            }
            // `Math.max` and its like: what a name gives, and at once the method that is read of it.
            macro_rules! method_of {
                ($v:expr) => {
                    if let Some(&Op::GetMethod(a, slot)) = ahead.as_slice().first()
                        && sp + 1 < st.len()
                        && let Some(f) =
                            near!(self.method_known(&func.ic_slots()[slot as usize], $v, a))
                    {
                        (st[sp], st[sp + 1]) = (f, $v);
                        sp += 2;
                        ahead.next();
                        continue;
                    }
                };
            }
            // Gives what is next to code of the host, which can do anything. An error ends the loop.
            macro_rules! host {
                ($e:expr) => {{
                    self.frames[fi].pc = pc!();
                    plain = false;
                    match synced!($e) {
                        Err(e) => {
                            self.stack.truncate(base + sp);
                            return Err(e);
                        }
                        Ok(v) => v,
                    }
                }};
            }
            macro_rules! branch {
                ($r:expr, $t:expr) => {{
                    let r: bool = $r;
                    if !r {
                        jump!($t);
                    }
                    continue;
                }};
            }

            loop {
                // Not copied out: each arm loads what it needs.
                let Some(op) = ahead.next() else {
                    return Ok(Stop::Other);
                };
                // An arm that is done goes on with the next instruction. One that isn't has changed nothing.
                match *op {
                    // With it every instruction has its place in the table, and none is checked against its end.
                    Op::Nop => continue,
                    Op::Pop => {
                        sp -= 1;
                        continue;
                    }
                    Op::Dup => put!(seen!(st[sp - 1])),
                    Op::Dup2 => {
                        let (a, b) = two!();
                        if sp + 2 <= st.len() {
                            st[sp] = a;
                            st[sp + 1] = b;
                            sp += 2;
                            continue;
                        }
                    }
                    Op::Swap => {
                        let (a, b) = two!();
                        (st[sp - 2], st[sp - 1]) = (b, a);
                        continue;
                    }
                    Op::Rot3 => {
                        let (a, (b, c)) = (st[sp - 3], two!());
                        (st[sp - 3], st[sp - 2], st[sp - 1]) = (c, a, b);
                        continue;
                    }
                    Op::Undef => put!(Slot::UNDEF),
                    Op::Null => put!(Slot::NULL),
                    Op::True => put!(Slot::TRUE),
                    Op::False => put!(Slot::FALSE),
                    Op::Uninit => put!(Slot::UNINIT),
                    Op::Int(i) => put!(Slot::finite(i as f64)),
                    Op::Const(i) => put!(self.consts[i as usize]),
                    Op::GetLocal(i) => put!(seen!(local!(i))),
                    Op::GetLocal2(a, b) => {
                        if sp + 2 <= st.len() {
                            st[sp] = seen!(local!(a));
                            st[sp + 1] = seen!(local!(b));
                            sp += 2;
                            continue;
                        }
                    }
                    Op::SetLocal(i) => {
                        sp -= 1;
                        local!(i) = st[sp];
                        continue;
                    }
                    Op::GetLocalChk(i, _) => {
                        let v = local!(i);
                        if !v.is_uninit() {
                            put!(seen!(v));
                        }
                    }
                    Op::NewCell(i) => {
                        let c = vm!(self.new_cell());
                        local!(i) = Slot(c);
                        continue;
                    }
                    Op::GetCell(i) => {
                        put!(self.cells.get(local!(i).0 as usize).copied().unwrap_or(Slot::UNINIT))
                    }
                    Op::GetCellChk(i, _) => {
                        if let Some(&v) = self.cells.get(local!(i).0 as usize)
                            && !v.is_uninit()
                        {
                            put!(v);
                        }
                    }
                    Op::SetCell(i) => {
                        if !self.heap.marking
                            && let Some(cell) = self.cells.get_mut(local!(i).0 as usize)
                        {
                            sp -= 1;
                            *cell = st[sp];
                            continue;
                        }
                    }
                    Op::GetUpval(i) => {
                        put!(self.cells[self.frames[fi].upvals[i as usize] as usize])
                    }
                    Op::GetUpvalChk(i, _) => {
                        let v = self.cells[self.frames[fi].upvals[i as usize] as usize];
                        if !v.is_uninit() {
                            put!(v);
                        }
                    }
                    Op::SetUpval(i) => {
                        if !self.heap.marking {
                            sp -= 1;
                            self.cells[self.frames[fi].upvals[i as usize] as usize] = st[sp];
                            continue;
                        }
                    }
                    Op::ScopeGet(slot, unit) => {
                        let scope = match scope {
                            Some(scope) => scope,
                            None => *scope.insert(vm!(self.closure_scope(base))),
                        };
                        if let Some(v) = self.scope_values.get(unit, scope, slot) {
                            method_of!(v);
                            put!(v);
                        }
                        cold_path();
                        if self.scope_values.called(unit, scope, slot, &mut st[sp..]) {
                            sp += 2;
                            ahead.next();
                            continue;
                        }
                        if host!(self.read_scope_top(unit, scope, slot)) {
                            ahead.next();
                        }
                        continue;
                    }
                    Op::ScopeSet(slot, unit) => {
                        if host!(self.write_scope_top(base, unit, slot)) {
                            continue;
                        }
                    }
                    Op::GetGlobal(g) => {
                        let v = Slot::pack(self.globals[g as usize]);
                        if !v.is_uninit() {
                            method_of!(v);
                            put!(v);
                        }
                    }
                    Op::This => {
                        let v = vm!(self.stack[base - 1]);
                        put!(v);
                    }

                    Op::GetProp(a, slot) => {
                        let o = st[sp - 1];
                        if let Some(v) = near!(self.read_known(func, slot as usize, o, a)) {
                            st[sp - 1] = v;
                            continue;
                        }
                        if is_host(&self.heap, o)
                            && let Some(v) = host!(self.read_host(o, a))
                        {
                            st[sp - 1] = v;
                            continue;
                        }
                    }
                    // What is read to be written again.
                    Op::GetPropW(a) => {
                        let o = st[sp - 1];
                        // `o.x++` and `o.x += 1` write it at once: where that was last, this reads.
                        if let Some(id) = o.obj()
                            && let Some(&Op::SetProp(b, slot)) = ahead.as_slice().get(1)
                            && a == b
                            && let ic = &func.ic_slots()[slot as usize]
                            && let global = self.realm.global_this
                            && let Some(v) = own_at(&self.heap, &self.shapes, global, id, a, ic)
                        {
                            st[sp - 1] = v;
                            continue;
                        }
                        let known = if is_host(&self.heap, o) {
                            host!(self.read_host(o, a))
                        } else if let Some(id) = o.obj() {
                            vm!(self.read_plain(id, a))
                        } else {
                            None
                        };
                        if let Some(v) = known {
                            st[sp - 1] = v;
                            continue;
                        }
                    }
                    Op::GetPropLocal(packed, a) => {
                        let o = local!(packed & 0xffff);
                        if let Some(v) = near!(self.read_known(func, (packed >> 16) as usize, o, a)) {
                            put!(v);
                        }
                        if is_host(&self.heap, o)
                            && let Some(v) = host!(self.read_host(o, a))
                        {
                            put!(v);
                        }
                    }
                    Op::SetProp(a, slot) => {
                        let (o, v) = two!();
                        if let Some(id) = o.obj()
                            && near!(self.write_known(&func.ic_slots()[slot as usize], id, a, v))
                        {
                            plain = false;
                            // Mostly a statement.
                            if matches!(ahead.as_slice().first(), Some(Op::Pop)) {
                                ahead.next();
                                sp -= 2;
                                continue;
                            }
                            put2!(v);
                        }
                        if is_host(&self.heap, o) {
                            if host!(self.write_host(o, a, v)).is_some() {
                                put2!(v);
                            }
                        } else if let Some(id) = o.obj()
                            && vm!(self.write_data(&func.ic_slots()[slot as usize], id, a, v))
                        {
                            plain = false;
                            put2!(v);
                        }
                    }
                    Op::DefineField(a) => {
                        let (o, v) = two!();
                        if let Some(id) = o.obj() {
                            vm!(self.define_slot(id, a, v));
                            sp -= 1;
                            continue;
                        }
                    }
                    Op::GetElem => {
                        let (o, k) = two!();
                        if k.is_num() {
                            if let Some(v) = element!(o, k.f()) {
                                put2!(v);
                            }
                            if is_host(&self.heap, o)
                                && let Some(v) = host!(self.read_host_at(o, k.f()))
                            {
                                put2!(v);
                            }
                        } else if k.is_str()
                            && let Some(id) = o.obj()
                            && let Some(v) = vm!(self.read_named(id, k))
                        {
                            put2!(v);
                        }
                    }
                    Op::GetElemLocalInt(arr, index) => {
                        let (o, k) = (local!(arr), f64::from(index));
                        if let Some(v) = element!(o, k) {
                            put!(v);
                        }
                        if is_host(&self.heap, o)
                            && let Some(v) = host!(self.read_host_at(o, k))
                        {
                            put!(v);
                        }
                    }
                    Op::GetElemLocalOff(off, arr, idx) => {
                        let (o, k) = (local!(arr), local!(idx));
                        if k.is_num() {
                            let k = k.f() + f64::from(off);
                            if let Some(v) = element!(o, k) {
                                put!(v);
                            }
                            if is_host(&self.heap, o)
                                && let Some(v) = host!(self.read_host_at(o, k))
                            {
                                put!(v);
                            }
                        } else if k.is_str()
                            && off == 0
                            && let Some(id) = o.obj()
                            && let Some(v) = vm!(self.read_named(id, k))
                        {
                            put!(v);
                        }
                    }
                    Op::SetElem | Op::SetElemDrop => {
                        let (o, k, v) = (st[sp - 3], st[sp - 2], st[sp - 1]);
                        let done = if k.is_num() {
                            set_element!(o, k.f(), v)
                        } else if k.is_str()
                            && let Some(id) = o.obj()
                        {
                            plain = false;
                            vm!(self.write_named(id, k, v))
                        } else {
                            false
                        };
                        if done {
                            sp -= 3;
                            if matches!(op, Op::SetElem) {
                                st[sp] = v;
                                sp += 1;
                            }
                            continue;
                        }
                    }
                    Op::PrepElemLocalOff(off, arr, idx) => {
                        let (o, k) = (local!(arr), local!(idx));
                        if k.is_num()
                            && sp + 2 <= st.len()
                            && let Some(id) = o.obj()
                            && matches!(
                                self.heap[id as usize].kind,
                                Kind::Bytes(_) | Kind::Array(_) | Kind::Ordinary
                            )
                        {
                            st[sp] = o;
                            st[sp + 1] =
                                if off == 0 { k } else { Slot::num(k.f() + f64::from(off)) };
                            sp += 2;
                            continue;
                        }
                    }
                    Op::SetElemLocalOff(off, arr, idx) => {
                        let (o, k, v) = (local!(arr), local!(idx), st[sp - 1]);
                        let done = if k.is_num() {
                            set_element!(o, k.f() + f64::from(off), v)
                        } else if k.is_str()
                            && off == 0
                            && let Some(id) = o.obj()
                        {
                            plain = false;
                            vm!(self.write_named(id, k, v))
                        } else {
                            false
                        };
                        if done {
                            sp -= 1;
                            continue;
                        }
                    }
                    Op::GetMethod(a, slot) => {
                        let o = st[sp - 1];
                        if sp < st.len()
                            && let Some(f) =
                                near!(self.method_known(&func.ic_slots()[slot as usize], o, a))
                        {
                            st[sp - 1] = f;
                            st[sp] = o;
                            sp += 1;
                            continue;
                        }
                    }

                    Op::NewObject(n) => {
                        if sp < st.len() {
                            let id = vm!(self.new_object_op());
                            made!(id);
                            if n != 0 {
                                self.heap[id as usize].props.reserve_exact(n as usize);
                            }
                            st[sp] = Slot::pack(Value::Obj(id));
                            sp += 1;
                            continue;
                        }
                    }
                    Op::NewArray(n) => {
                        if sp < st.len() {
                            let id = synced!(self.new_array_from_stack(n as usize));
                            made!(id);
                            st[sp] = Slot::pack(Value::Obj(id));
                            sp += 1;
                            continue;
                        }
                    }
                    Op::ToAddend => {
                        let v = st[sp - 1];
                        if v.is_str() || v.is_num() {
                            continue;
                        }
                    }
                    // Without room the error is raised where the place of this instruction is known.
                    Op::Concat(n) if self.atoms.bufs_len() < self.gc.max_strings as usize => {
                        let n = n as usize;
                        let from = &st[sp - n..sp];
                        let mut buf = [0; 192];
                        if let Some(len) = self.atoms.write_parts(from, &mut buf)
                            && let Ok(text) = std::str::from_utf8(&buf[..len])
                            && let Ok(id) = vm!(self.string_of_str_checked(text))
                        {
                            sp -= n;
                            put!(Slot::pack(Value::Str(id)));
                        }
                        let from = &st[sp - n..sp];
                        if from.iter().all(|p| p.is_str()) {
                            let mut parts = std::mem::take(&mut self.concat_parts);
                            parts.extend(from.iter().map(|p| p.payload()));
                            let long: usize = parts.iter().map(|p| self.atoms.byte_len(*p)).sum();
                            let v = if long <= crate::ops::MAX_STRING_LEN {
                                vm!(self.concat_strs_checked(&parts))
                            } else {
                                Value::Uninit
                            };
                            parts.clear();
                            self.concat_parts = parts;
                            if let Value::Str(_) = v {
                                sp -= n;
                                put!(Slot::pack(v));
                            }
                        }
                    }
                    Op::WriteKey => {
                        let (o, k) = two!();
                        if (k.is_str() || k.is_num())
                            && let Some(id) = o.obj()
                            && matches!(
                                self.heap[id as usize].kind,
                                Kind::Ordinary | Kind::Array(_) | Kind::Bytes(_)
                            )
                        {
                            continue;
                        }
                    }
                    Op::ToKey => {
                        let k = st[sp - 1];
                        if k.is_str() || k.is_num() {
                            continue;
                        }
                    }

                    Op::Add => {
                        numbers!(x, y => Slot::num(x + y));
                        let (a, b) = two!();
                        if let Some(v) = vm!(self.joined(a, b)) {
                            put2!(v);
                        }
                    }
                    Op::Sub => {
                        numbers!(x, y => Slot::num(x - y));
                        let (a, b) = two!();
                        if let Some(r) = times!(Arith::Sub, a, b) {
                            put2!(r);
                        }
                    }
                    Op::Mul => numbers!(x, y => Slot::num(x * y)),
                    Op::Div => numbers!(x, y => Slot::num(x / y)),
                    Op::Mod => numbers!(x, y => arith_num(Arith::Mod, x, y)),
                    Op::BitAnd => {
                        numbers!(x, y => Slot::finite((to_i32(x) & to_i32(y)) as f64))
                    }
                    Op::BitOr => {
                        numbers!(x, y => Slot::finite((to_i32(x) | to_i32(y)) as f64))
                    }
                    Op::BitXor => {
                        numbers!(x, y => Slot::finite((to_i32(x) ^ to_i32(y)) as f64))
                    }
                    Op::Shl => {
                        numbers!(x, y => Slot::finite(to_i32(x).wrapping_shl(to_i32(y) as u32) as f64))
                    }
                    Op::Shr => {
                        numbers!(x, y => Slot::finite(to_i32(x).wrapping_shr(to_i32(y) as u32) as f64))
                    }
                    Op::UShr => numbers!(x, y => {
                        Slot::finite((to_i32(x) as u32).wrapping_shr(to_i32(y) as u32) as f64)
                    }),
                    Op::BitNot => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            st[sp - 1] = Slot::finite(!to_i32(a.f()) as f64);
                            continue;
                        }
                    }
                    Op::Lt => ordered!(Arith::Lt, <),
                    Op::Le => ordered!(Arith::Le, <=),
                    Op::Gt => ordered!(Arith::Gt, >),
                    Op::Ge => ordered!(Arith::Ge, >=),
                    Op::StrictEq | Op::StrictNe => {
                        let (a, b) = two!();
                        if let Some(r) = same(&self.heap, &self.atoms, a, b) {
                            put2!(Slot::bool(r == matches!(op, Op::StrictEq)));
                        }
                    }
                    Op::Eq | Op::Ne => {
                        let (a, b) = two!();
                        if let Some(r) = alike(&self.heap, &self.atoms, a, b) {
                            put2!(Slot::bool(r == matches!(op, Op::Eq)));
                        }
                    }
                    Op::AddI(k) => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            st[sp - 1] = Slot::num(a.f() + f64::from(k));
                            continue;
                        }
                    }
                    Op::SubI(k) => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            st[sp - 1] = Slot::num(a.f() - f64::from(k));
                            continue;
                        }
                    }
                    Op::MulI(k) => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            st[sp - 1] = Slot::num(a.f() * f64::from(k));
                            continue;
                        }
                    }
                    Op::DivI(k) => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            st[sp - 1] = Slot::num(a.f() / f64::from(k));
                            continue;
                        }
                    }
                    Op::ArithI(op, k) => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            let x = a.f();
                            // `i % 3` of a whole number, without a call.
                            if op == Arith::Mod && k > 0 && f64::from(x as i32) == x && x > 0.0 {
                                st[sp - 1] = Slot::index((x as u32 % k as u32) as usize);
                                continue;
                            }
                            st[sp - 1] = arith_num(op, x, f64::from(k));
                            continue;
                        }
                    }
                    Op::ArithLocals(op, a, b) => {
                        let (a, b) = (local!(a), local!(b));
                        if a.is_num() && b.is_num() {
                            put!(arith_num(op, a.f(), b.f()));
                        } else if let Some(r) = vm!(self.compared(op, a, b, &mut plain)) {
                            put!(r);
                        }
                    }
                    Op::ArithLocalR(op, b) => {
                        let (a, b) = (st[sp - 1], local!(b));
                        if a.is_num() && b.is_num() {
                            st[sp - 1] = arith_num(op, a.f(), b.f());
                            continue;
                        } else if let Some(r) = vm!(self.compared(op, a, b, &mut plain)) {
                            st[sp - 1] = r;
                            continue;
                        }
                    }
                    Op::ArithLocalL(op, a) => {
                        let (a, b) = (local!(a), st[sp - 1]);
                        if a.is_num() && b.is_num() {
                            st[sp - 1] = arith_num(op, a.f(), b.f());
                            continue;
                        } else if let Some(r) = vm!(self.compared(op, a, b, &mut plain)) {
                            st[sp - 1] = r;
                            continue;
                        }
                    }
                    Op::Neg => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            st[sp - 1] = Slot::num(-a.f());
                            continue;
                        }
                    }
                    Op::ToNumber | Op::ToNumeric => {
                        if st[sp - 1].is_num() {
                            continue;
                        }
                    }
                    Op::Inc => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            st[sp - 1] = Slot::num(a.f() + 1.0);
                            continue;
                        }
                    }
                    Op::Dec => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            st[sp - 1] = Slot::num(a.f() - 1.0);
                            continue;
                        }
                    }
                    Op::Not => {
                        let v = st[sp - 1];
                        if let Some(r) = text_truth(&self.atoms, v) {
                            st[sp - 1] = Slot::bool(!r);
                            continue;
                        }
                    }
                    Op::ToStr => {
                        if st[sp - 1].is_str() {
                            continue;
                        }
                    }
                    Op::AddLocal(i) => {
                        let (a, b) = (local!(i), st[sp - 1]);
                        if a.is_num() && b.is_num() {
                            local!(i) = Slot::num(a.f() + b.f());
                            sp -= 1;
                            continue;
                        } else if let Some(v) = vm!(self.grown(a, b)) {
                            local!(i) = v;
                            sp -= 1;
                            continue;
                        }
                    }
                    Op::AddLocalI(i, k) => {
                        let v = local!(i);
                        if v.is_num() {
                            local!(i) = Slot::num(v.f() + f64::from(k));
                            continue;
                        }
                    }
                    Op::SubLocalI(i, k) => {
                        let v = local!(i);
                        if v.is_num() {
                            local!(i) = Slot::num(v.f() - f64::from(k));
                            continue;
                        }
                    }
                    Op::IncLocal(i) => {
                        let v = local!(i);
                        if v.is_num() {
                            local!(i) = Slot::num(v.f() + 1.0);
                            continue;
                        }
                    }
                    Op::DecLocal(i) => {
                        let v = local!(i);
                        if v.is_num() {
                            local!(i) = Slot::num(v.f() - 1.0);
                            continue;
                        }
                    }
                    Op::ForLoopLt(ab, t) | Op::ForLoopLe(ab, t) => {
                        let (i, n) = (local!(ab & 0xffff), local!(ab >> 16));
                        if i.is_num() && n.is_num() && back!() {
                            let next = i.f() + 1.0;
                            local!(ab & 0xffff) = Slot::num(next);
                            let on =
                                next < n.f() || matches!(op, Op::ForLoopLe(..)) && next <= n.f();
                            if on {
                                jump!(t);
                            }
                            continue;
                        }
                    }
                    Op::LocalStore(kind, x, y) => {
                        let a = local!(x >> 16);
                        let r = if kind < bc::LOCAL_OP_GET_ELEM {
                            let b = local!(y);
                            if a.is_num() && b.is_num() {
                                let (a, b) = (a.f(), b.f());
                                Some(Slot::num(match kind {
                                    bc::LOCAL_OP_ADD => a + b,
                                    bc::LOCAL_OP_SUB => a - b,
                                    bc::LOCAL_OP_MUL => a * b,
                                    _ => a / b,
                                }))
                            } else {
                                match kind {
                                    bc::LOCAL_OP_SUB => times!(Arith::Sub, a, b),
                                    _ => None,
                                }
                            }
                        } else if kind == bc::LOCAL_OP_GET_ELEM {
                            let k = local!(y & 0xffff);
                            if k.is_num() {
                                element!(a, k.f() + f64::from((y >> 16) as u8))
                            } else if k.is_str()
                                && (y >> 16) as u8 == 0
                                && let Some(id) = a.obj()
                            {
                                vm!(self.read_named(id, k))
                            } else {
                                None
                            }
                        } else {
                            let k = f64::from(y as i32);
                            a.is_num().then(|| {
                                let a = a.f();
                                Slot::num(match kind {
                                    bc::LOCAL_OP_ADD_I => a + k,
                                    bc::LOCAL_OP_SUB_I => a - k,
                                    bc::LOCAL_OP_SUB_IMM => k - a,
                                    bc::LOCAL_OP_MUL_I => a * k,
                                    _ => a / k,
                                })
                            })
                        };
                        if let Some(r) = r {
                            local!(x as u8) = r;
                            continue;
                        }
                    }

                    Op::Jump(t) => {
                        if is_ahead!(t) || back!() {
                            jump!(t);
                            continue;
                        }
                    }
                    Op::JumpIfFalse(t) => {
                        let v = st[sp - 1];
                        if let Some(r) = text_truth(&self.atoms, v) {
                            sp -= 1;
                            branch!(r, t);
                        }
                    }
                    Op::JumpIfTrue(t) => {
                        let v = st[sp - 1];
                        if let Some(r) = text_truth(&self.atoms, v)
                            && (!r || is_ahead!(t) || back!())
                        {
                            sp -= 1;
                            branch!(!r, t);
                        }
                    }
                    Op::JumpUnless(cmp, t) => {
                        let (a, b) = two!();
                        if a.is_num() && b.is_num() {
                            sp -= 2;
                            branch!(compare(cmp, a.f(), b.f()), t);
                        }
                        if let Some(r) = vm!(self.compared(cmp, a, b, &mut plain)) {
                            sp -= 2;
                            branch!(r == Slot::TRUE, t);
                        }
                    }
                    Op::JumpUnlessI(cmp, k, t) => {
                        let a = st[sp - 1];
                        if a.is_num() {
                            sp -= 1;
                            branch!(compare(cmp, a.f(), f64::from(k)), t);
                        }
                    }
                    Op::JumpIfFalseLtLocal(ab, t) => {
                        let (a, b) = (local!(ab & 0xffff), local!(ab >> 16));
                        if a.is_num() && b.is_num() {
                            branch!(a.f() < b.f(), t);
                        }
                        if let Some(r) = vm!(self.compared(Arith::Lt, a, b, &mut plain)) {
                            branch!(r == Slot::TRUE, t);
                        }
                    }
                    Op::JumpIfFalseLeLocal(ab, t) => {
                        let (a, b) = (local!(ab & 0xffff), local!(ab >> 16));
                        if a.is_num() && b.is_num() {
                            branch!(a.f() <= b.f(), t);
                        }
                        if let Some(r) = vm!(self.compared(Arith::Le, a, b, &mut plain)) {
                            branch!(r == Slot::TRUE, t);
                        }
                    }
                    Op::JumpIfFalseKeep(t) | Op::JumpIfTrueKeep(t) => {
                        let v = st[sp - 1];
                        if let Some(r) = text_truth(&self.atoms, v) {
                            if r == matches!(op, Op::JumpIfTrueKeep(_)) {
                                jump!(t);
                            } else {
                                sp -= 1;
                            }
                            continue;
                        }
                    }
                    Op::JumpIfNotNullishKeep(t) => {
                        let v = st[sp - 1];
                        if !v.is_lbl() {
                            if v.is_nullish() {
                                sp -= 1;
                            } else {
                                jump!(t);
                            }
                            continue;
                        }
                    }
                    Op::JumpIfNotUndef(t) => {
                        let v = st[sp - 1];
                        if !v.is_lbl() {
                            branch!(v.is_undef(), t);
                        }
                    }
                    Op::OptChain(t) => {
                        let v = st[sp - 1];
                        if !v.is_lbl() {
                            if v.is_nullish() {
                                st[sp - 1] = Slot::UNDEF;
                                jump!(t);
                            }
                            continue;
                        }
                    }
                    Op::PushCatch(t) | Op::PushFinally(t) => {
                        self.handlers.push(Handler { pc: t, sp: sp as u32 });
                        continue;
                    }
                    Op::PopTry => {
                        if self.handlers.len() > self.frames[fi].hbase as usize {
                            self.handlers.pop();
                        }
                        continue;
                    }
                    Op::GetIter(slot, _) => {
                        let from = st[sp - 1];
                        if let Some(id) = vm!(self.walk(from)) {
                            made!(id);
                            sp -= 1;
                            local!(slot) = Slot::pack(Value::Obj(id));
                            local!(slot + 1) = Slot::UNDEF;
                            continue;
                        }
                    }
                    Op::IterClose(slot) | Op::IterCloseQuiet(slot) => {
                        let it = local!(slot);
                        if vm!(self.closes_quietly(it)) {
                            local!(slot) = Slot::UNDEF;
                            continue;
                        }
                    }
                    Op::IterNext(slot, exit) => {
                        let (it, next) = (local!(slot), local!(slot + 1));
                        if sp < st.len()
                            && next.is_undef()
                            && let Some(id) = it.obj()
                            && let Some(v) = vm!(self.next_item(id))
                        {
                            if v.is_uninit() {
                                local!(slot) = Slot::UNDEF;
                                jump!(exit);
                            } else {
                                st[sp] = v;
                                sp += 1;
                            }
                            continue;
                        }
                    }

                    Op::Closure(idx) => {
                        if sp < st.len() {
                            let id = vm!(self.make_closure(idx));
                            made!(id);
                            st[sp] = Slot::pack(Value::Obj(id));
                            sp += 1;
                            continue;
                        }
                    }
                    Op::Call(argc) => {
                        cold_path();
                        let argc = argc as usize;
                        let at = sp - argc - 2;
                        if let Some(id) = st[at].obj()
                            && let Kind::Closure(_) = self.heap[id as usize].kind
                        {
                            called!(self.call_closure(id, fi, pc!(), base + at, argc, None), at);
                        } else if self.budget.get() > NATIVE_FUEL
                            && let Some(id) = st[at].obj()
                            && let Kind::Native { fast, .. } = self.heap[id as usize].kind
                            && fast as u8 > FastMath::ClassMethod as u8
                            && let Some(v) = match (argc, two!()) {
                                (1, (_, x)) if x.is_num() && of_number(fast, 0.0).is_some() => {
                                    of_number(fast, x.f())
                                }
                                (2, (x, y))
                                    if x.is_num()
                                        && y.is_num()
                                        && of_numbers(fast, 0.0, 0.0).is_some() =>
                                {
                                    of_numbers(fast, x.f(), y.f())
                                }
                                _ => vm!(self.fast_native(fast, base + at, argc)),
                            }
                        {
                            *self.budget.get_mut() -= NATIVE_FUEL;
                            self.host.meter.fuel += NATIVE_FUEL;
                            // A sum of calls.
                            if v.is_num()
                                && matches!(ahead.as_slice().first(), Some(Op::Add))
                                && let Some(x) = at.checked_sub(1).map(|i| st[i])
                                && x.is_num()
                            {
                                st[at - 1] = Slot::num(x.f() + v.f());
                                sp = at;
                                ahead.next();
                                continue;
                            }
                            st[at] = v;
                            sp = at + 1;
                            continue;
                        } else if let Some(id) = st[at].obj()
                            && let Kind::HostObject(_) = self.heap[id as usize].kind
                            && let Some(Some(target)) = self.scope_values.target(id, st[at + 1])
                        {
                            // A function of the program that the host keeps.
                            called!(
                                if target.types.is_some() {
                                    self.call_typed_plain(id, &target, fi, pc!(), base + at, argc)
                                } else {
                                    (st[at], st[at + 1]) = (Slot::pack(Value::Obj(target.callee)), target.this);
                                    self.call_closure(target.callee, fi, pc!(), base + at, argc, None)
                                },
                                at
                            );
                        }
                        cold_path();
                        self.frames[fi].pc = pc!();
                        plain = false;
                        self.stack.truncate(base + sp);
                        if self.call_op(argc)? {
                            if self.park {
                                return Ok(Stop::Parked);
                            }
                            next_frame!();
                        }
                        sp = self.stack.len() - base;
                        make_room(&mut self.stack);
                        st = &mut self.stack[base..];
                        continue;
                    }
                    Op::New(argc) => {
                        cold_path();
                        self.frames[fi].pc = pc!();
                        plain = false;
                        self.stack.truncate(base + sp);
                        if self.construct_op(argc as usize)? {
                            next_frame!();
                        }
                        sp = self.stack.len() - base;
                        make_room(&mut self.stack);
                        st = &mut self.stack[base..];
                        continue;
                    }
                    Op::Return => {
                        cold_path();
                        let (v, f) = (st[sp - 1], &self.frames[fi]);
                        if matches!(f.kind, FrameKind::Normal) && !f.is_base && fi > 0 {
                            if !matches!(self.frames[fi - 1].kind, FrameKind::Native(..)) {
                                sp = self.return_plain(fi, v);
                                fi -= 1;
                                continue 'frame;
                            }
                            cold_path();
                            if vm!(self.called_again(func, v)) {
                                jump!(0);
                                sp = func.nlocals as usize;
                                plain = false;
                                continue;
                            }
                            let handlers = self.frames[fi].hbase as usize;
                            self.stack.truncate(base - 2);
                            self.stack.push(v);
                            self.handlers.truncate(handlers);
                            if let Some(f) = self.frames.pop() {
                                self.retire_frame(f);
                            }
                            next_frame!();
                        }
                        if let FrameKind::Typed(_, result) = f.kind {
                            if result.takes(v)
                                && !f.is_base
                                && fi > 0
                                && !matches!(self.frames[fi - 1].kind, FrameKind::Native(..))
                            {
                                sp = self.return_plain(fi, v);
                                fi -= 1;
                                continue 'frame;
                            }
                            self.stack.truncate(base + sp - 1);
                            let v = self.end_typed(v)?;
                            self.stack.push(v);
                            next_frame!();
                        }
                    }
                    _ => {}
                }
                cold_path();
                self.stack.truncate(base + sp);
                self.frames[fi].pc = pc!() - 1;
                return Ok(Stop::Other);
            }
        }
    }
}
