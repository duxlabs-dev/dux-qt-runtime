//! Runs [`Ops`] programs: the code that needs no JavaScript engine.
//!
//! `None` means "let the bytecode do it", which starts from the beginning. That is over once a run has begun to have
//! effects: then the VM only does the one operation at hand, see [`slow`], and the run goes on.

use std::cell::RefCell;
use std::mem::take;
use std::rc::Rc;

use crate::body::{Body, Direct};
use dux_qml::native::{bit, math};
use dux_qml::unit::{AS, BitFn, FunctionKind, Op, Ops};
use smallvec::SmallVec;

use crate::atom::Atom;
use crate::context::{Ctx, Place, Scope, property};
use crate::engine::Engine;
use crate::error::Error;
use crate::js::{Js, Operation, emit};
use crate::link::Doc;
use crate::object::Obj;
use crate::suspend::Ran;
use crate::types::{Member, MethodInfo, PropTy, SigId, Slot, Ty};
use crate::value::{TypeValue, Value};

mod counted;

type Stack = SmallVec<[Value; 8]>;
type Args = SmallVec<[Value; 4]>;

pub(crate) struct Frame {
    scope: Rc<Scope>,
    func: u32,
    at: usize,
    args: Args,
    run: Run,
}

/// What a run knows besides its place.
#[derive(Default)]
struct Run {
    stack: Stack,
    /// For each `try` around: how high the stack is there, and where an error goes.
    catches: SmallVec<[(usize, u32); 1]>,
    /// Whether what it calls may have it wait, see [`Engine::suspend`].
    waits: bool,
    /// Whether it had an effect, or may have had one.
    begun: bool,
    /// How many operations the VM did.
    left: u32,
    /// How often a loop began anew, and how much was read from objects of the JavaScript heap, which is dear from here.
    turns: u32,
    reads: u32,
    /// The operation at hand. One that is given up leaves its operands on the stack, for the VM to take.
    op: usize,
    /// What the function is given that it calls next, see [`Step::Call`].
    inputs: Args,
}

/// From so many operations on, the VM does a run cheaper as a whole: it is entered once instead of for each.
const POOR: u32 = 3;

/// The same for the reads of a run with loops. Of one that may start over, `MOST_READS` are enough.
const POOR_READS: u32 = 16;
const MOST_READS: u32 = 64;

impl Run {
    /// Goes on after an error where it is caught.
    fn catch(&mut self, scope: &Scope, func: u32, e: &Error) -> Option<usize> {
        let (height, to) = self.catches.pop()?;
        self.stack.truncate(height);
        let doc = scope.ctx.doc();
        let ignored = doc.program(doc.function(func)).is_some_and(|ops| matches!(ops.get(to as usize), Some(Op::Pop)));
        let thrown = if ignored { None } else { e.thrown.clone() };
        // Numbers and the like can be thrown too.
        let value = thrown.map(|r| scope.engine().map_or(Value::Undefined, |e| e.js().thrown(&r)));
        self.stack.push(value.unwrap_or_default());
        Some(to as usize)
    }
}

/// Why a run stops. It goes on after the operation at hand, and is no larger than a value, as most of them end here.
enum Step {
    Return(Value),
    /// The function gets [`Run::inputs`].
    Call(Rc<Scope>, u32),
    /// What it called has it wait, and gives the result later.
    Wait(Rc<Parked>),
}

const _: () = assert!(size_of::<Option<Result<Step, Error>>>() == size_of::<Value>());

/// The calls that wait, the innermost last: what goes on when the result of its call is there.
#[derive(Default)]
pub(crate) struct Parked(RefCell<Vec<Frame>>);

impl Parked {
    /// Has the innermost get what it waits for.
    pub(crate) fn go_on(&self, e: &Engine, result: Result<Value, Error>) {
        let mut callers = self.0.take();
        if callers.is_empty() {
            return;
        }
        let scope = callers[0].scope.clone();
        // The innermost gets its result at once.
        for f in &callers[..callers.len() - 1] {
            e.js().enter(&f.scope.ctx, f.func, f.at - 1, false);
        }
        if let Err(error) = run_calls(&mut callers, Turn::Give(result)) {
            e.warn(&described(&scope, error));
        }
    }

    /// It never goes on.
    pub(crate) fn forget(&self) {
        self.0.take();
    }
}

pub fn run(scope: &Rc<Scope>, func: u32, args: &[Value]) -> Option<Result<Value, Error>> {
    let ended = |r| match r {
        Ran::Ended(v) => v,
        Ran::Waits => Value::Undefined,
    };
    Some(run_as(scope, func, args, false)?.map(ended))
}

/// The same for a function whose result nobody needs.
pub(crate) fn run_waiting(scope: &Rc<Scope>, func: u32, args: &[Value]) -> Option<Result<Ran, Error>> {
    run_as(scope, func, args, true)
}

#[inline]
fn run_as(scope: &Rc<Scope>, func: u32, args: &[Value], waits: bool) -> Option<Result<Ran, Error>> {
    // Most call nothing, or only what calls nothing, and need no frames.
    let body = scope.function(func);
    let mut run = Run { waits, ..Run::default() };
    let mut result = steps(scope, func, body, args, &mut run, 0)?;
    let frame = |at, run| Frame { scope: scope.clone(), func, at, args: args.iter().cloned().collect(), run };
    let (caller, inner, turn) = loop {
        match result {
            Ok(Step::Return(v)) => {
                return Some(match returned(scope, func, body, v) {
                    Ok(v) => Ok(Ran::Ended(v.settled())),
                    Err(e) => Err(described(scope, e)),
                });
            }
            Err(e) => return Some(Err(described(scope, e))),
            Ok(Step::Call(target, callee)) if !waits => {
                let engine = match scope.engine() {
                    Ok(e) => e,
                    Err(e) => return Some(Err(e)),
                };
                engine.js().enter(&scope.ctx, func, run.op, false);
                let mut inner = Run::default();
                let called = target.function(callee);
                let given = match steps(&target, callee, called, &run.inputs, &mut inner, 0) {
                    Some(Ok(Step::Return(v))) => returned(&target, callee, called, v),
                    Some(Err(e)) => Err(e),
                    None => engine.call_live(&target, callee, &run.inputs, false),
                    Some(Ok(step)) => {
                        let inputs = take(&mut run.inputs);
                        let inner = Frame { scope: target, func: callee, at: 0, args: inputs, run: inner };
                        break (frame(run.op + 1, run), Some(inner), Turn::Run(Some(step)));
                    }
                };
                engine.js().leave();
                run.inputs.clear();
                // It has begun, so it doesn't give up.
                let at = run.op + 1;
                result = give_result(scope, func, body, args, &mut run, at, given)?;
            }
            Ok(step) => break (frame(0, run), None, Turn::Run(Some(step))),
        }
    };
    // Frames are large, and most runs that need any have few. The next one gets their place again.
    let engine = scope.engine().ok();
    let mut frames = engine.as_ref().map(Engine::call_frames).unwrap_or_default();
    frames.push(caller);
    frames.extend(inner);
    let result = run_calls(&mut frames, turn);
    frames.clear();
    if let Some(e) = engine {
        e.keep_call_frames(frames);
    }
    Some(result.map_err(|e| described(scope, e)))
}

/// Goes on with the result of a call.
fn give_result(
    scope: &Rc<Scope>,
    func: u32,
    body: &Body,
    args: &[Value],
    run: &mut Run,
    at: usize,
    result: Result<Value, Error>,
) -> Option<Result<Step, Error>> {
    match result {
        Ok(v) => {
            let next = || following(body, scope.ctx.doc().program(body)?, at);
            run.stack.push(kept(scope, v, None, next));
            steps(scope, func, body, args, run, at)
        }
        Err(e) => {
            let e = located(scope, func, at - 1, e);
            match run.catch(scope, func, &e) {
                Some(to) => steps(scope, func, body, args, run, to),
                None => Some(Err(e)),
            }
        }
    }
}

/// Runs up to the end or the next call that has to be made with a frame of its own.
fn steps(
    scope: &Rc<Scope>,
    func: u32,
    body: &Body,
    args: &[Value],
    run: &mut Run,
    start: usize,
) -> Option<Result<Step, Error>> {
    if start == 0 && !body.takes() {
        return None;
    }
    let mut at = start;
    let result = loop {
        let error = match execute(scope, func, body, args, run, at) {
            None if run.begun => match slow(scope, func, body, run) {
                Ok(None) => {
                    at = run.op + 1;
                    continue;
                }
                Ok(Some(parked)) => break Some(Ok(Step::Wait(parked))),
                Err(e) => e,
            },
            Some(Err(e)) => e,
            other => break other,
        };
        let error = located(scope, func, run.op, error);
        match run.catch(scope, func, &error) {
            Some(to) => at = to,
            None => break Some(Err(error)),
        }
    };
    if !matches!(result, Some(Ok(Step::Call(..) | Step::Wait(_)))) {
        body.learn(result.is_none() || run.left >= POOR || run.turns > 0 && run.reads >= POOR_READS);
    }
    #[cfg(feature = "profile-qml")]
    if start == 0
        && let Some(ops) = scope.ctx.doc().program(body)
    {
        let counts = scope.ctx.doc().counts(func);
        if result.is_some() {
            counts.native.set(counts.native.get() + 1);
        } else if let Some(op) = ops.get(run.op) {
            counts.miss(&op);
        }
    }
    result
}

/// Makes an error of native code one that JavaScript could catch, at this op.
#[cold]
fn located(scope: &Scope, func: u32, op: usize, e: Error) -> Error {
    if e.thrown.is_some() {
        return e;
    }
    let Ok(engine) = scope.engine() else { return e };
    let js = engine.js();
    js.enter(&scope.ctx, func, op, false);
    let e = js.raise(e);
    js.leave();
    e
}

#[cold]
fn described(scope: &Scope, e: Error) -> Error {
    match scope.engine() {
        Ok(engine) => engine.js().described(e),
        Err(_) => e,
    }
}

/// A result as the function declares it.
#[inline]
fn returned(scope: &Scope, func: u32, body: &Body, v: Value) -> Result<Value, Error> {
    if body.typed_result { typed(scope, func, v) } else { Ok(v) }
}

fn typed(scope: &Scope, func: u32, v: Value) -> Result<Value, Error> {
    let (doc, engine) = (scope.ctx.doc(), scope.engine()?);
    if !doc.is_void(&engine, func) {
        return doc.coerce_result(&engine, func, v.passed());
    }
    if !matches!(v, Value::Undefined) {
        engine.js().check_void(&engine, &v);
    }
    Ok(v)
}

/// What [`run_calls`] does next.
enum Turn {
    /// Goes on with the innermost function, after what it came to if that is known.
    Run(Option<Step>),
    /// Gives it the result of its call.
    Give(Result<Value, Error>),
}

fn run_calls(frames: &mut Vec<Frame>, mut turn: Turn) -> Result<Ran, Error> {
    let leave = |f: &Frame| {
        if let Ok(e) = f.scope.engine() {
            e.js().leave();
        }
    };
    // All but the innermost have entered a call.
    loop {
        let depth = frames.len();
        let Some(frame) = frames.last_mut() else { break };
        let (func, waits) = (frame.func, frame.run.waits);
        let body = frame.scope.function(func);
        let result = match turn {
            Turn::Run(step) => match step {
                Some(step) => Some(Ok(step)),
                None => steps(&frame.scope, func, body, &frame.args, &mut frame.run, frame.at),
            },
            Turn::Give(given) => give_result(&frame.scope, func, body, &frame.args, &mut frame.run, frame.at, given),
        };
        let result = match result {
            Some(Ok(Step::Call(..))) if depth > 10_000 => {
                frame.run.inputs.clear();
                frame.at = frame.run.op + 1;
                turn = Turn::Give(Err(Error::new("RangeError: Maximum call stack size exceeded.")));
                continue;
            }
            Some(Ok(Step::Call(scope, callee))) => {
                if let Ok(e) = frame.scope.engine() {
                    e.js().enter(&frame.scope.ctx, func, frame.run.op, false);
                }
                frame.at = frame.run.op + 1;
                let args = take(&mut frame.run.inputs);
                frames.push(Frame { scope, func: callee, at: 0, args, run: Run { waits, ..Run::default() } });
                turn = Turn::Run(None);
                continue;
            }
            Some(Ok(Step::Wait(parked))) => {
                frame.at = frame.run.op + 1;
                frames[..depth - 1].iter().for_each(leave);
                *parked.0.borrow_mut() = take(frames);
                return Ok(Ran::Waits);
            }
            Some(Ok(Step::Return(v))) => returned(&frame.scope, func, body, v),
            Some(Err(e)) => Err(e),
            None => {
                let engine = frame.scope.engine()?;
                let result = engine.call_live(&frame.scope, func, &frame.args, waits);
                if waits && let Some(parked) = engine.js().parked() {
                    frames.pop();
                    frames.iter().for_each(leave);
                    *parked.0.borrow_mut() = take(frames);
                    return Ok(Ran::Waits);
                }
                result
            }
        };
        frames.pop();
        match frames.last() {
            Some(caller) => leave(caller),
            None => return result.map(|v| Ran::Ended(v.settled())),
        }
        turn = Turn::Give(result);
    }
    Ok(Ran::Ended(Value::Undefined))
}

/// Whether an argument is what the parameter's type makes of it.
fn fits(ty: &PropTy, arg: &Value) -> bool {
    match (ty, arg) {
        (PropTy::Native(Ty::Int), Value::Number(n)) => n.to_bits() == f64::from(*n as i32).to_bits(),
        (PropTy::Native(Ty::Real), Value::Number(_))
        | (PropTy::Native(Ty::String), Value::String(_))
        | (PropTy::Native(Ty::Bool), Value::Bool(_))
        | (PropTy::Native(Ty::Var), _) => true,
        _ => false,
    }
}

/// Puts the arguments on the stack, as the function's parameters take them.
fn enter(scope: &Scope, func: u32, body: &Body, args: &[Value], stack: &mut Stack) -> Option<()> {
    let (coerced, copies): (_, Args);
    let mut args = args;
    // Calling an annotated function copies them all.
    if body.typed() && args.iter().any(|v| matches!(v, Value::Live(_))) {
        copies = args.iter().map(|v| v.clone().passed()).collect();
        args = &copies;
    }
    if body.typed_params {
        let engine = scope.engine().ok()?;
        let sig = scope.ctx.doc().signature(&engine, func).ok()?;
        let missing = Value::Undefined;
        let wrong = |(i, ty): (usize, &Option<PropTy>)| {
            let arg = args.get(i).unwrap_or(&missing);
            ty.as_ref().filter(|ty| !fits(ty, arg)).map(|_| arg)
        };
        let mut wrong = sig.params.iter().enumerate().filter_map(wrong).peekable();
        if wrong.peek().is_some() {
            // Converting one from the JavaScript heap can run code, which the bytecode would again.
            if wrong.any(|v| matches!(v, Value::Js(_))) {
                return None;
            }
            coerced = scope.ctx.doc().coerce_arguments(&engine, func, args).ok()?;
            args = &coerced;
        }
    }
    for i in 0..body.params as usize {
        stack.push(kept(scope, args.get(i).cloned().unwrap_or_default(), None, || None));
    }
    Some(())
}

/// What a value becomes that code goes on with, given the ops that follow: JavaScript would have an object of its own
/// for a colour or a list, tied to the property it is from. The ops that only look into it don't need that.
#[inline(always)]
fn kept(scope: &Scope, v: Value, from: Option<(&Obj, Slot)>, next: impl FnOnce() -> Option<Next>) -> Value {
    if goes_on_as_it_is(&v) { v } else { hold(scope, v, from, next()) }
}

/// The same for what a property of this name gave. Few values need to know which it was.
#[inline(always)]
fn kept_of(scope: &Scope, v: Value, o: &Obj, name: Atom, next: impl FnOnce() -> Option<Next>) -> Value {
    if goes_on_as_it_is(&v) {
        return v;
    }
    let from = origin(o, o.member_in(Some(&scope.ctx), name));
    hold(scope, v, from.map(|s| (o, s)), next())
}

/// `item.count++` or `item.count += 2` where nobody hears of it: what it is then and what comes next, if that could be
/// done at once. Not in a binding, which reads it first and then hears of it.
fn count_up(scope: &Scope, doc: &Doc, ops: Ops, mut at: usize, item: &Value) -> Option<(f64, usize)> {
    let (Value::Object(o), Some(Op::Get(name))) = (item, ops.get(at)) else { return None };
    if o.engine().capturing() {
        return None;
    }
    at += if let Some(Op::Plus) = ops.get(at + 1) { 2 } else { 1 };
    let (Some(Op::Number(by)), Some(op)) = (ops.get(at), ops.get(at + 1)) else { return None };
    let by = match op {
        Op::Add => by,
        Op::Sub => -by,
        _ => return None,
    };
    if !matches!(ops.get(at + 2), Some(Op::Set(to)) if to == name) {
        return None;
    }
    let Member::Prop(slot) = o.member_in(Some(&scope.ctx), doc.string(name))? else { return None };
    let n = o.untracked_number(slot)? + by;
    o.assign_unheard(slot, Value::Number(n)).ok()?;
    Some((n, at + 3))
}

#[inline(always)]
fn goes_on_as_it_is(v: &Value) -> bool {
    matches!(
        v,
        Value::Undefined
            | Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Object(_)
            | Value::List(_)
            | Value::Type(_)
            | Value::Js(_)
            | Value::Live(_)
    )
}

#[inline(never)]
fn hold(scope: &Scope, v: Value, from: Option<(&Obj, Slot)>, next: Option<Next>) -> Value {
    let whole = matches!(v, Value::Array(_) | Value::Date(_));
    let mut from = from;
    match next.unwrap_or_default() {
        [Some(Op::Get(_) | Op::GetOptional(..)), ..] if !whole || matches!(v, Value::Array(_)) => return v,
        [Some(Op::Local(_) | Op::Number(_)), Some(Op::Index), ..] if matches!(v, Value::Array(_)) => return v,
        [Some(Op::Call(_, 0) | Op::NewDate(_, 1)), ..] if matches!(v, Value::Date(_)) => return v,
        [Some(Op::Call(_, 2)), ..]
        | [Some(Op::Load(_)), Some(Op::Call(_, 2)), ..]
        | [Some(Op::Load(_)), Some(Op::Get(_)), Some(Op::Call(_, 2))]
            if matches!(v, Value::Date(_)) =>
        {
            return v;
        }
        [Some(Op::Add | Op::Not | Op::JumpIfFalse(_)), ..] => return v,
        // Lists are the same when they come from the same property.
        [Some(Op::Eq | Op::Ne | Op::StrictEq | Op::StrictNe), ..] if !matches!(v, Value::Array(_)) => return v,
        [Some(Op::Return), ..] => return v,
        [Some(Op::SetFree(_)), Some(Op::Pop), ..] if !whole => return v,
        // A date in a variable is a copy. Only a setter called on the property itself changes that.
        [Some(Op::Callee(_)), ..] => {}
        _ if matches!(v, Value::Date(_)) => from = None,
        _ => {}
    }
    match scope.engine() {
        Ok(e) => e.js().hold(v, from),
        Err(_) => v,
    }
}

type Next = [Option<Op>; 3];

/// The ops after one, for [`kept`]. What a function returns goes on in its caller, unlike what a binding gives.
#[cold]
fn following(body: &Body, ops: Ops, mut at: usize) -> Option<Next> {
    // Jumps only go forward.
    while let Some(Op::Jump(to)) = ops.get(at) {
        at = to as usize;
    }
    let next: Next = ops.next(at);
    (body.kind == FunctionKind::Binding || !matches!(next, [Some(Op::Return), ..])).then_some(next)
}

/// The property a value came from.
fn origin(o: &Obj, m: Option<Member>) -> Option<Slot> {
    match m {
        Some(Member::Prop(slot)) if !o.is_destroyed() => Some(slot),
        _ => None,
    }
}

/// How many values an op takes from the stack, of those that can leave it to the VM.
fn operands(op: &Op) -> usize {
    match *op {
        Op::Get(_)
        | Op::GetOptional(..)
        | Op::Neg
        | Op::Plus
        | Op::TypeOf
        | Op::Text
        | Op::SetFree(_)
        | Op::Throw
        | Op::FindField(..) => 1,
        Op::Callee(_) => 1,
        Op::Add
        | Op::Sub
        | Op::Mul
        | Op::Div
        | Op::Rem
        | Op::Lt
        | Op::Le
        | Op::Gt
        | Op::Ge
        | Op::Eq
        | Op::Ne
        | Op::StrictEq
        | Op::StrictNe
        | Op::Bit(_)
        | Op::Index
        | Op::As
        | Op::Set(_) => 2,
        Op::SetIndex => 3,
        Op::Math(_, n) | Op::CallFree(_, n) | Op::NewDate(_, n) => n.into(),
        Op::Call(_, n) | Op::CallFreeHeld(_, n) | Op::CallValue(n) | Op::New(n) => usize::from(n) + 1,
        Op::CallHeld(_, n) => usize::from(n) + 2,
        _ => 0,
    }
}

/// Carries out the operation at hand as JavaScript would, whatever its operands. Gives what waits when it does.
#[cold]
#[inline(never)]
fn slow(scope: &Rc<Scope>, func: u32, body: &Body, run: &mut Run) -> Result<Option<Rc<Parked>>, Error> {
    run.left += 1;
    let lost = || Error::new("The code failed to load");
    let op = scope.ctx.doc().program(body).and_then(|ops| ops.get(run.op)).ok_or_else(lost)?;
    let engine = scope.engine()?;
    let js = engine.js();
    let below = run.stack.len().checked_sub(operands(&op)).ok_or_else(lost)?;
    let mut args: Args = match op {
        // It stays for the call.
        Op::Callee(_) => run.stack[below..].iter().cloned().collect(),
        _ => run.stack.drain(below..).collect(),
    };
    let waits = run.waits
        && matches!(op, Op::Call(..) | Op::CallHeld(..) | Op::CallFree(..) | Op::CallFreeHeld(..) | Op::CallValue(_));
    js.enter(&scope.ctx, func, run.op, waits);
    let value = compute(scope, body, &engine, op, &mut args, waits);
    js.leave();
    let parked = if waits { js.parked() } else { None };
    let value = value?;
    if parked.is_none() {
        // The next op starts with what this one gave.
        run.stack.push(value);
    }
    Ok(parked)
}

fn compute(
    scope: &Rc<Scope>,
    body: &Body,
    engine: &Engine,
    op: Op,
    args: &mut Args,
    waits: bool,
) -> Result<Value, Error> {
    let js = engine.js();
    let doc = scope.ctx.doc();
    let name = |i: u32| Value::String(doc.string(i).str().into());
    let load = |i: u32, called: bool| {
        let (v, from) = scope.get_from(body.first + i, called)?;
        Ok::<_, Error>(kept(scope, v, from.as_ref().map(|(o, s)| (o, *s)), || None))
    };
    // A function in a property is called on the object that has it.
    let called_on = |i: u32| match scope.callee(body.first + i) {
        Some(Place::Member(o, Member::Prop(_))) => Value::Object(o),
        _ => Value::Undefined,
    };
    let call = |f: Value, this: Value, args: &[Value], named: Option<Value>| {
        js.at_object(false);
        if let Some(r) = engine.call_value(&f, &this, args, waits) {
            return r;
        }
        js.at_object(true);
        match named {
            Some(name) => js.operate(Operation::NoMethod, &[this, name]),
            None => js.operate(Operation::NoFunction, &[f]),
        }
    };
    let what = match op {
        Op::Load(i) => return load(i, false),
        Op::Get(i) | Op::GetOptional(i, _) => {
            js.at_object(args[0].is_nullish());
            if let Value::Js(o) = &args[0] {
                return js.read_of(o, doc.string(i).str());
            }
            args.push(name(i));
            Operation::Get
        }
        Op::Index => {
            js.at_object(args[0].is_nullish());
            Operation::Get
        }
        Op::Callee(i) => {
            if let Value::Js(o) = &args[0] {
                return js.read_of(o, doc.string(i).str());
            }
            args.push(name(i));
            Operation::Method
        }
        Op::CalleeFree(i) => return load(i, true),
        Op::Set(i) => {
            args.insert(1, name(i));
            Operation::Set
        }
        Op::SetIndex => Operation::Set,
        Op::SetFree(i) => {
            let v = args.pop().unwrap_or_default();
            scope.set(body.first + i, v.clone().settled())?;
            return Ok(v);
        }
        Op::Call(i, _) => {
            let this = args.remove(0);
            js.at_object(true);
            if let Value::Js(o) = &this {
                return engine.call_method_of(o, doc.string(i).str(), args, waits);
            }
            let f = js.operate(Operation::Method, &[this.clone(), name(i)])?;
            return call(f, this, args, Some(name(i)));
        }
        Op::CallHeld(i, _) => {
            let (this, held) = (args.remove(0), args.remove(0));
            js.at_object(true);
            let f = if held.is_nullish() { js.operate(Operation::Method, &[this.clone(), name(i)])? } else { held };
            return call(f, this, args, Some(name(i)));
        }
        Op::CallFree(i, _) => return call(load(i, true)?, called_on(i), args, None),
        Op::CallFreeHeld(i, _) => {
            let held = args.remove(0);
            let f = if held.is_nullish() { load(i, true)? } else { held };
            return call(f, called_on(i), args, None);
        }
        Op::CallValue(_) => return call(args.remove(0), Value::Undefined, args, None),
        Op::NewDate(i, _) => {
            args.insert(0, load(i, false)?);
            Operation::New
        }
        Op::New(_) => Operation::New,
        Op::Text => return call(js.global("String").unwrap_or_default(), Value::Undefined, args, None),
        Op::As => return call(js.global(AS).unwrap_or_default(), Value::Undefined, args, None),
        Op::FindField(i, field) => {
            args.insert(0, load(i, false)?);
            args.insert(1, name(field));
            Operation::Find
        }
        Op::Math(f, _) => {
            args.insert(0, Value::from(format!("{f:?}").to_lowercase()));
            Operation::Math
        }
        Op::Add => Operation::Add,
        Op::Sub => Operation::Sub,
        Op::Mul => Operation::Mul,
        Op::Div => Operation::Div,
        Op::Rem => Operation::Rem,
        Op::Neg => Operation::Neg,
        Op::Plus => Operation::Plus,
        Op::Lt => Operation::Lt,
        Op::Le => Operation::Le,
        Op::Gt => Operation::Gt,
        Op::Ge => Operation::Ge,
        Op::Eq => Operation::Eq,
        Op::Ne => Operation::Ne,
        Op::StrictEq => Operation::StrictEq,
        Op::StrictNe => Operation::StrictNe,
        Op::TypeOf => Operation::TypeOf,
        Op::Throw => Operation::Throw,
        Op::Bit(f) => match f {
            BitFn::And => Operation::And,
            BitFn::Or => Operation::Or,
            BitFn::Xor => Operation::Xor,
            BitFn::Shl => Operation::Shl,
            BitFn::Shr => Operation::Shr,
            BitFn::UShr => Operation::UShr,
        },
        _ => return Err(Error::new(format!("{op:?} has no operands to refuse"))),
    };
    js.operate(what, args)
}

fn execute(
    scope: &Rc<Scope>,
    func: u32,
    body: &Body,
    args: &[Value],
    run: &mut Run,
    start: usize,
) -> Option<Result<Step, Error>> {
    let mut at = start;
    let doc = scope.ctx.doc();
    let (base, ops) = (body.first, doc.program(body)?);
    if at == 0 && (body.params > 0 || body.typed_params) && !run.begun {
        enter(scope, func, body, args, &mut run.stack)?;
    }
    let mut receiver: Option<(u32, Obj)> = None;
    loop {
        run.op = at;
        let stack = &mut run.stack;
        // A settled numeric read can use the same receiver past arithmetic.
        // Any other operation, including a getter or conversion, ends the run.
        // Keep this test off the dispatch path when there is no receiver to carry.
        if receiver.is_some() {
            match ops.get(at) {
                Some(Op::Load(_) | Op::Div | Op::Mul | Op::Sub | Op::Rem | Op::Math(..)) => {}
                Some(Op::Add) if matches!(&stack[..], [.., Value::Number(_), Value::Number(_)]) => {}
                _ => receiver = None,
            }
        }
        let op = ops.get(at)?;
        at += 1;
        match op {
            // Offsets and scales are common. Apply a literal directly to the top of the stack.
            Op::Number(n) => {
                if let Some(Value::Number(x)) = stack.last_mut() {
                    let is = match ops.get(at) {
                        Some(Op::StrictEq | Op::Eq) => Some(*x == n),
                        Some(Op::StrictNe | Op::Ne) => Some(*x != n),
                        Some(Op::Lt) => Some(*x < n),
                        Some(Op::Le) => Some(*x <= n),
                        Some(Op::Gt) => Some(*x > n),
                        Some(Op::Ge) => Some(*x >= n),
                        _ => None,
                    };
                    if let Some(is) = is {
                        stack.pop();
                        at += 1;
                        decide(stack, ops, &mut at, is);
                        continue;
                    }
                    match ops.get(at) {
                        Some(Op::Add) => *x += n,
                        Some(Op::Sub) => *x -= n,
                        Some(Op::Mul) => *x *= n,
                        Some(Op::Div) => *x /= n,
                        _ => {
                            stack.push(Value::Number(n));
                            continue;
                        }
                    }
                    at += 1;
                } else {
                    stack.push(Value::Number(n));
                }
            }
            Op::Bool(_) | Op::String(_) | Op::Null | Op::Undefined
                if let Some(is) = stack.last().and_then(|v| is_literal(doc, ops, at, v, || Some(op))) =>
            {
                stack.pop();
                at += 1;
                decide(stack, ops, &mut at, is);
            }
            Op::Bool(b) => stack.push(Value::Bool(b)),
            Op::String(i) => stack.push(Value::String(doc.text(i))),
            Op::Null => stack.push(Value::Null),
            Op::Undefined => stack.push(Value::Undefined),
            // An error is thrown again by the bytecode, with its place and stack.
            Op::Load(i) => {
                let previous = receiver.take();
                let object = match doc.direct(base + i) {
                    Some(Direct::Id(i)) => {
                        drop(previous);
                        scope.ctx.id(i.into())
                    }
                    Some(Direct::Param(i)) => {
                        let v = args.get(usize::from(i)).cloned().unwrap_or_default();
                        stack.push(kept(scope, v, None, || following(body, ops, at)));
                        continue;
                    }
                    Some(source @ (Direct::Root(slot) | Direct::Scope(slot))) => {
                        let owner = match source {
                            Direct::Scope(_) => scope.obj.upgrade(),
                            _ => scope.ctx.root(),
                        };
                        let Some(o) = owner else {
                            stack.push(Value::Undefined);
                            continue;
                        };
                        if previous.is_some()
                            && let Some(n) = o.ready_number(slot.into())
                        {
                            o.engine().track(&o, slot.into());
                            stack.push(Value::Number(n));
                            receiver = previous;
                            continue;
                        }
                        drop(previous);
                        let v = o.read(slot.into());
                        stack.push(kept(scope, v, Some((&o, slot.into())), || following(body, ops, at)));
                        continue;
                    }
                    None => {
                        let held = previous.and_then(|(key, obj)| (key == i).then_some(obj));
                        if let Some(o) = held.or_else(|| doc.receiver(base + i, &scope.ctx)) {
                            let Some(Op::Get(key)) = ops.get(at) else {
                                stack.push(Value::Object(o));
                                continue;
                            };
                            let name = doc.string(key);
                            if let Some(Member::Prop(s)) = o.member_in(Some(&scope.ctx), name) {
                                at += 1;
                                if let Some(v) = o.ready_value(s)
                                    && goes_on_as_it_is(&v)
                                {
                                    o.engine().track(&o, s);
                                    stack.push(v);
                                    receiver = Some((i, o));
                                } else {
                                    let v = o.read(s);
                                    let from = (!o.is_destroyed()).then_some((&o, s));
                                    stack.push(kept(scope, v, from, || following(body, ops, at)));
                                }
                                continue;
                            }
                            // `Style.Side.Left`: the enums of a type stay as they are.
                            if let Some(Op::Get(member)) = ops.get(at + 1)
                                && o.ty().singleton
                                && !o.is_destroyed()
                            {
                                let known = doc.known_enum(base + i, at);
                                if let Some(n) = known.or_else(|| {
                                    let n = enum_of(&o, name, doc.string(member))?;
                                    doc.keep_enum(base + i, at, n);
                                    Some(n)
                                }) {
                                    at += 2;
                                    stack.push(Value::from(n));
                                    continue;
                                }
                            }
                            stack.push(Value::Object(o));
                            continue;
                        }
                        if let Some(Op::Get(key)) = ops.get(at)
                            && let Some(v) = scope.of_type(base + i, doc.string(key))
                        {
                            at += 1;
                            stack.push(v);
                            continue;
                        }
                        let (v, from) = scope.get_from(base + i, false).ok()?;
                        let from = from.as_ref().map(|(o, s)| (o, *s));
                        stack.push(kept(scope, v, from, || following(body, ops, at)));
                        continue;
                    }
                };
                // `item.width`, without a turn on the stack.
                if let Some(o) = &object
                    && let Some(Op::Get(key)) = ops.get(at)
                    && !o.ty().singleton
                    && let Some(v) = property(&scope.ctx, o, doc.string(key))
                {
                    at += 1;
                    stack.push(kept_of(scope, v, o, doc.string(key), || following(body, ops, at)));
                    continue;
                }
                stack.push(Value::object(object));
            }
            Op::Get(i) | Op::GetOptional(i, _) => {
                let o = stack.pop()?;
                if let Op::GetOptional(_, end) = op
                    && o.is_nullish()
                {
                    stack.push(Value::Undefined);
                    at = end as usize;
                    continue;
                }
                let name = doc.string(i);
                if let Value::Object(obj) = &o
                    && obj.ty().singleton
                    && !obj.is_destroyed()
                    && obj.ty().any_member(name).is_none()
                {
                    // As in the JS bridge, a singleton also stands for its type.
                    if let Some(n) = obj.ty().enum_value(name)
                        && obj.lookup(name).is_none()
                    {
                        stack.push(Value::from(n));
                        continue;
                    }
                    if let Some(Op::Get(key)) = ops.get(at)
                        && let Some(n) = enum_of(obj, name, doc.string(key))
                    {
                        at += 1;
                        stack.push(Value::from(n));
                        continue;
                    }
                }
                let v = match &o {
                    Value::Js(r) => {
                        run.reads += 1;
                        scope.engine().ok().and_then(|e| e.js().read_data(r, name.str()))
                    }
                    // `typeof item.itemAt === "function"`: no function has to be made for it.
                    Value::Object(obj)
                        if matches!(ops.get(at), Some(Op::TypeOf))
                            && !obj.is_destroyed()
                            && matches!(
                                obj.member_in(Some(&scope.ctx), name),
                                Some(Member::Method(_) | Member::Signal(_))
                            ) =>
                    {
                        at += 1;
                        let v = type_name(doc, ops, &mut at, "function");
                        stack.push(v);
                        continue;
                    }
                    Value::Live(b) => {
                        get(&scope.ctx, &b.now(), name).map(|v| kept(scope, v, None, || following(body, ops, at)))
                    }
                    Value::Object(obj) => {
                        get(&scope.ctx, &o, name).map(|v| kept_of(scope, v, obj, name, || following(body, ops, at)))
                    }
                    _ => get(&scope.ctx, &o, name).map(|v| kept(scope, v, None, || following(body, ops, at))),
                };
                let Some(v) = v else {
                    stack.push(o);
                    return None;
                };
                stack.push(v);
            }
            Op::Add => {
                let [.., a, b] = &stack[..] else { return None };
                let v = match (a, b) {
                    (Value::Number(x), Value::Number(y)) => Value::Number(x + y),
                    (Value::String(_) | Value::Url(_), _) | (_, Value::String(_) | Value::Url(_)) => {
                        let (x, y) = (concat(a)?, concat(b)?);
                        let len = x.len() + y.len();
                        // The VM throws, at the right place.
                        if len > psychoscript::MAX_JOINED_LEN {
                            return None;
                        }
                        let mut s = String::with_capacity(len);
                        s.push_str(&x);
                        s.push_str(&y);
                        Value::from(s)
                    }
                    _ => Value::Number(num(a)? + num(b)?),
                };
                give(stack, 2, v);
            }
            Op::Sub => arith(stack, |a, b| a - b)?,
            Op::Mul => arith(stack, |a, b| a * b)?,
            Op::Div => arith(stack, |a, b| a / b)?,
            Op::Rem => arith(stack, |a, b| a % b)?,
            Op::Neg => {
                let n = num(stack.last()?)?;
                give(stack, 1, Value::Number(-n));
            }
            Op::Plus => {
                let n = num(stack.last()?)?;
                give(stack, 1, Value::Number(n));
            }
            Op::Not => {
                let is = !truthy(&stack.pop()?);
                decide(stack, ops, &mut at, is);
            }
            Op::Lt => compare(stack, ops, &mut at, |o| o.is_lt())?,
            Op::Le => compare(stack, ops, &mut at, |o| o.is_le())?,
            Op::Gt => compare(stack, ops, &mut at, |o| o.is_gt())?,
            Op::Ge => compare(stack, ops, &mut at, |o| o.is_ge())?,
            Op::StrictEq | Op::StrictNe => {
                let [.., a, b] = &stack[..] else { return None };
                let eq = strict_eq(a, b)?;
                stack.truncate(stack.len() - 2);
                decide(stack, ops, &mut at, eq == matches!(op, Op::StrictEq));
            }
            Op::Eq | Op::Ne => {
                let [.., a, b] = &stack[..] else { return None };
                let eq = loose_eq(a, b)?;
                stack.truncate(stack.len() - 2);
                decide(stack, ops, &mut at, eq == matches!(op, Op::Eq));
            }
            Op::Jump(to) => at = to as usize,
            Op::Loop(to) => {
                run.turns += 1;
                if run.reads >= MOST_READS && !run.begun {
                    body.rest();
                    return None;
                }
                at = to as usize;
            }
            Op::Leave => return None,
            Op::JumpIfFalse(to) => {
                if !truthy(&stack.pop()?) {
                    at = to as usize;
                }
            }
            Op::JumpIfFalsyKeep(to) => keep(stack, &mut at, to, |v| !truthy(v))?,
            Op::JumpIfTruthyKeep(to) => keep(stack, &mut at, to, truthy)?,
            Op::JumpIfNotNullishKeep(to) => keep(stack, &mut at, to, |v| !v.is_nullish())?,
            Op::Math(f, n) => {
                let first = stack.len().checked_sub(n as usize)?;
                let args = stack[first..].iter().map(num).collect::<Option<SmallVec<[f64; 4]>>>()?;
                give(stack, n.into(), Value::Number(math(f, &args)?));
            }
            Op::As => {
                let [.., v, ty] = &stack[..] else { return None };
                let is = match (v, ty) {
                    (Value::Undefined | Value::Null, _) => false,
                    (Value::Object(o), Value::Type(t)) => match &**t {
                        TypeValue::Type { ty, .. } => o.ty().is(ty),
                        TypeValue::Namespace { .. } | TypeValue::Enum { .. } => return None,
                    },
                    _ => return None,
                };
                stack.pop();
                if !is {
                    *stack.last_mut()? = Value::Null;
                }
            }
            Op::Bit(f) => {
                let [.., a, b] = &stack[..] else { return None };
                let n = bit(f, num(a)?, num(b)?);
                give(stack, 2, Value::Number(n));
            }
            Op::Index => {
                let [.., o, key] = &stack[..] else { return None };
                run.reads += u32::from(matches!(o, Value::Js(_)));
                let v = index(scope, o, key)?;
                give(stack, 2, kept(scope, v, None, || following(body, ops, at)));
            }
            Op::SkipNullish(end) => {
                if stack.last()?.is_nullish() {
                    *stack.last_mut()? = Value::Undefined;
                    at = end as usize;
                }
            }
            Op::Counted(bound, end) => {
                return counted::run(scope, func, ops, args, bound, end).map(|v| Ok(Step::Return(v)));
            }
            Op::Set(_) | Op::SetFree(_) => {
                let free;
                let (o, member) = match op {
                    Op::Set(i) => {
                        let [.., Value::Object(o), _] = &stack[..] else { return None };
                        (o, o.member_in(Some(&scope.ctx), doc.string(i))?)
                    }
                    Op::SetFree(i) => {
                        let member;
                        (free, member) = match scope.own_property(base + i) {
                            Some((o, slot)) => (o, Member::Prop(slot)),
                            None => match scope.callee(base + i)? {
                                Place::Member(o, member) => (o, member),
                                _ => return None,
                            },
                        };
                        (&free, member)
                    }
                    _ => unreachable!(),
                };
                let Member::Prop(slot) = member else { return None };
                if o.is_destroyed() || o.ty().brief(slot).has(crate::flag::READONLY) {
                    return None;
                }
                run.begun = true;
                if let Err(v) = o.assign_unheard(slot, stack.last()?.clone().settled()) {
                    let engine = o.engine();
                    engine.js().enter(&scope.ctx, func, at - 1, false);
                    let result = engine.js().assign(o, slot, v);
                    engine.js().leave();
                    if let Err(e) = result {
                        return Some(Err(e));
                    }
                }
                if let Op::Set(_) = op {
                    // The value takes the place of the object.
                    stack.swap_remove(stack.len() - 2);
                }
            }
            Op::Local(i) => {
                let v = stack.get(i as usize)?;
                if let Some(is) = is_literal(doc, ops, at + 1, v, || ops.get(at)) {
                    at += 2;
                    decide(stack, ops, &mut at, is);
                } else {
                    stack.push(v.clone());
                }
            }
            Op::SetLocal(i) => {
                if let Some(Op::Pop) = ops.get(at) {
                    at += 1;
                    *stack.get_mut(i as usize)? = stack.pop()?;
                } else {
                    *stack.get_mut(i as usize)? = stack.last()?.clone();
                }
            }
            Op::Dup => {
                if let Some((n, next)) = count_up(scope, doc, ops, at, stack.last()?) {
                    run.begun = true;
                    at = next;
                    *stack.last_mut()? = Value::Number(n);
                } else {
                    stack.push(stack.last()?.clone());
                }
            }
            Op::TypeOf => {
                let name = type_of(stack.last()?)?;
                *stack.last_mut()? = type_name(doc, ops, &mut at, name);
            }
            Op::Text => {
                if !matches!(stack.last()?, Value::String(_)) {
                    let text = Value::String(concat(stack.last()?)?);
                    *stack.last_mut()? = text;
                }
            }
            Op::TypeOfFree(i) => {
                let v = scope.get(base + i).unwrap_or_default();
                let name = match type_of(&v) {
                    Some(name) => Value::str(name),
                    None => scope.engine().ok()?.js().operate(Operation::TypeOf, &[v]).ok()?,
                };
                stack.push(name);
            }
            Op::Try(to) => run.catches.push((stack.len(), to)),
            Op::EndTry => drop(run.catches.pop()),
            Op::RegExp(source, flags) => {
                let js = scope.engine().ok()?;
                // `text.replace(/…/, "…")` needs no object for the expression.
                if let [Some(Op::String(with)), Some(Op::Call(name, 2))] = ops.next(at)
                    && let Some(Value::String(text)) = stack.last()
                    && *doc.string(name).str() == *"replace"
                    && let Some(new) = js.js().replace_text(text, &doc.text(source), &doc.text(flags), &doc.text(with))
                {
                    at += 2;
                    if let Some(new) = new {
                        give(stack, 1, Value::from(new));
                    }
                    continue;
                }
                stack.push(js.js().regexp(&doc.text(source), &doc.text(flags)));
            }
            // Before anything else happened the bytecode does it, with its own stack.
            Op::Throw | Op::SetIndex | Op::New(_) | Op::CallValue(_) => {
                run.begun |= !matches!(op, Op::Throw);
                return None;
            }
            Op::Callee(i) => {
                if let Value::Js(date) = stack.last()?
                    && let Some(ms) = shift_date(scope, doc, i, date, stack, ops.next::<5>(at))
                {
                    run.begun = true;
                    at += 5;
                    *stack.last_mut()? = Value::Number(ms);
                    continue;
                }
                let fixed = match stack.last()? {
                    Value::Js(script) => scope
                        .engine()
                        .ok()?
                        .library(script)
                        .is_some_and(|l| l.ctx.doc().declared(doc.string(i)).is_some()),
                    Value::Object(o) if !o.is_destroyed() => {
                        matches!(o.member_in(Some(&scope.ctx), doc.string(i)), Some(Member::Method(_)))
                    }
                    Value::String(_) => true,
                    _ => false,
                };
                if !fixed {
                    return refuse(run);
                }
                stack.push(Value::Undefined);
            }
            Op::CalleeFree(i) => match scope.callee(base + i)? {
                Place::Member(_, Member::Method(_)) | Place::Declared(_) => stack.push(Value::Undefined),
                Place::Value(f @ Value::Js(_)) => stack.push(f),
                _ => return refuse(run),
            },
            Op::FindField(free, field) => {
                let Value::String(key) = stack.last()? else { return None };
                let (o, Member::Prop(slot)) = local_member(scope, base + free)? else { return None };
                let Value::Js(array) = o.ready_value(slot)? else { return None };
                o.engine().track(&o, slot);
                let v = o.engine().js().find_data(&array, doc.string(field).str(), key)?;
                give(stack, 1, v);
            }
            Op::Call(_, argc) | Op::CallHeld(_, argc) | Op::CallFree(_, argc) | Op::CallFreeHeld(_, argc) => {
                // Where the arguments begin, and all that the call takes.
                let first = stack.len().checked_sub(argc.into())?;
                if let Op::Call(name, 2) = op {
                    if let [.., Value::Object(o), Value::Date(a), Value::Date(b)] = &stack[..]
                        && !o.is_destroyed()
                        && let Some(Member::Method(i)) = o.member_in(Some(&scope.ctx), doc.string(name))
                        && let MethodInfo::Qml { func, doc, .. } = o.ty().methods[i as usize]
                        && let doc = &o.ty().docs[doc as usize]
                        && let f = doc.function(func)
                        && o.scope_in(doc, f.component).is_some()
                        && let Some(equal) = calendar_comparison(doc, f, o.engine().js(), *a, *b)
                    {
                        run.begun = true;
                        give(stack, 3, Value::Bool(equal));
                        continue;
                    }
                    for v in &mut stack[first..] {
                        if matches!(v, Value::Date(_)) {
                            *v = kept(scope, take(v), None, || None);
                        }
                    }
                }
                let mut below = first;
                if matches!(op, Op::CallHeld(..) | Op::CallFreeHeld(..)) {
                    below = below.checked_sub(1)?;
                    if !stack[below].is_nullish() {
                        return refuse(run);
                    }
                }
                let place = match op {
                    Op::Call(name, _) | Op::CallHeld(name, _) => {
                        below = below.checked_sub(1)?;
                        let receiver = &stack[below];
                        let name = doc.string(name);
                        if argc == 0
                            && let Value::Object(qt) = receiver
                            && qt.is_class(&crate::builtin::QT)
                            && *name.str() == *"locale"
                            && let Some(Value::Js(date)) = below.checked_sub(1).map(|i| &stack[i])
                            && let Some(text) = in_system_locale(scope, body, ops, at, qt.engine(), date)
                        {
                            return Some(Ok(Step::Return(text)));
                        }
                        if let &Value::Date(ms) = receiver
                            && argc == 0
                        {
                            let field = scope.engine().ok()?.js().date_field(ms, name.str())?;
                            stack.truncate(below);
                            stack.push(Value::Number(field));
                            continue;
                        }
                        if let Value::Js(a) = receiver
                            && let Op::Call(field, 0) = op
                            && let [
                                Some(Op::Local(other)),
                                Some(Op::Call(second, 0)),
                                Some(cmp @ (Op::StrictEq | Op::StrictNe)),
                            ] = ops.next::<3>(at)
                            && field == second
                            && let Some(Value::Js(b)) = stack.get(other as usize)
                            && let Some(eq) = scope.engine().ok()?.js().same_date_field(a, b, name.str())
                        {
                            stack.pop();
                            at += 3;
                            decide(stack, ops, &mut at, eq == matches!(cmp, Op::StrictEq));
                            continue;
                        }
                        if let Value::Js(date) = receiver
                            && let name = name.str()
                            && matches!(name.get(..3), Some("get" | "set"))
                            && let Some(v) = scope.engine().ok()?.js().date_method(date, name, &stack[first..])
                        {
                            // A setter changed the object.
                            run.begun |= name.starts_with("set");
                            stack.truncate(below);
                            stack.push(Value::Number(v));
                            continue;
                        }
                        if let Value::String(text) = receiver
                            && let name = name.str()
                            && let engine = scope.engine().ok()?
                            && let Some(v) = string_method(engine.js(), text, name, &stack[first..])
                            && engine.js().original_string_method(name)
                        {
                            stack.truncate(below);
                            stack.push(v);
                            continue;
                        }
                        if let Value::Js(array) = receiver
                            && *name.str() == *"push"
                            && let [v] = &stack[first..]
                            && matches!(v, Value::String(_) | Value::Number(_) | Value::Js(_) | Value::Object(_))
                            && let Some(len) = scope.engine().ok()?.js().push(array, v)
                        {
                            run.begun = true;
                            stack.truncate(below);
                            stack.push(len);
                            continue;
                        }
                        match receiver {
                            Value::Object(o) if let Some(m) = o.member_in(Some(&scope.ctx), name) => {
                                Place::Member(o.clone(), m)
                            }
                            Value::Js(script)
                                if let Some(library) = scope.engine().ok()?.library(script)
                                    && let Some(callee) = library.ctx.doc().declared(name) =>
                            {
                                run.begun = true;
                                run.inputs.extend(stack.drain(first..));
                                stack.truncate(below);
                                return Some(Ok(Step::Call(library, callee)));
                            }
                            _ => return refuse(run),
                        }
                    }
                    Op::CallFree(free, _) | Op::CallFreeHeld(free, _) => match scope.callee(base + free) {
                        Some(place) => place,
                        None => return refuse(run),
                    },
                    _ => unreachable!(),
                };
                run.begun = true;
                if let Place::Declared(callee) = place {
                    run.inputs.extend(stack.drain(first..));
                    stack.truncate(below);
                    return Some(Ok(Step::Call(scope.clone(), callee)));
                }
                let Place::Member(o, member) = place else { return None };
                if o.is_destroyed() {
                    return None;
                }
                let (engine, waits) = (o.engine(), run.waits);
                let method = match member {
                    Member::Method(i) => Some(&o.ty().methods[i as usize]),
                    Member::Signal(i) if usize::from(argc) <= o.ty().signals[i as usize].params.len() => None,
                    _ => return None,
                };
                // Taken when nothing gives up any more. Only compiled code goes on with a value that is still live.
                let inputs = &mut run.inputs;
                let mut hand = |live: bool| {
                    let given = stack[first..].iter_mut().map(take);
                    given.for_each(|v| inputs.push(if live { v } else { v.settled() }));
                    stack.truncate(below);
                };
                let result = match (method, member) {
                    (Some(&MethodInfo::Qml { func: callee, doc, .. }), _) => {
                        let doc = &o.ty().docs[doc as usize];
                        let f = doc.function(callee);
                        let target = o.scope_in(doc, f.component)?;
                        hand(true);
                        if f.native.is_some() {
                            return Some(Ok(Step::Call(target, callee)));
                        }
                        engine.js().enter(&scope.ctx, func, at - 1, false);
                        engine.call_live(&target, callee, inputs, waits)
                    }
                    (Some(_), Member::Method(i)) => {
                        hand(false);
                        engine.js().enter(&scope.ctx, func, at - 1, waits);
                        engine.call_method(&o, i, inputs)
                    }
                    (_, Member::Signal(i)) => {
                        hand(false);
                        engine.js().enter(&scope.ctx, func, at - 1, false);
                        emit(&o, SigId::signal(i as usize), inputs)
                    }
                    _ => return None,
                };
                run.inputs.clear();
                engine.js().leave();
                let parked = if waits { engine.js().parked() } else { None };
                match result {
                    Err(e) => return Some(Err(e)),
                    Ok(_) if let Some(parked) = parked => return Some(Ok(Step::Wait(parked))),
                    Ok(v) => {
                        let v = kept(scope, v, None, || following(body, ops, at));
                        run.stack.push(v);
                    }
                }
            }
            Op::NewDate(free, count) => {
                if !matches!(scope.find(base + free), crate::context::Found::Global(_)) {
                    return None;
                }
                let engine = scope.engine().ok()?;
                let js = engine.js();
                let v = js.with(|ctx| {
                    let ms = match count {
                        0 => None,
                        1 => Some(match stack.last()? {
                            Value::Number(ms) | Value::Date(ms) => *ms,
                            Value::Js(date) => ctx.date_ms(date.get(ctx)?)?,
                            _ => return None,
                        }),
                        _ => return None,
                    };
                    let date = ctx.numeric_date(ms)?;
                    Some(js.from_js(ctx, date))
                })?;
                give(stack, count.into(), v);
            }
            Op::Array(n) | Op::Object(_, n) => {
                let start = stack.len().checked_sub(n as usize)?;
                let values = &stack[start..];
                let engine = scope.engine().ok()?;
                let js = engine.js();
                let v = match op {
                    Op::Object(first, _) => js.object_literal(doc, first, values),
                    _ => js.array(values),
                };
                stack.truncate(start);
                stack.push(v);
            }
            Op::Pop => drop(stack.pop()?),
            Op::Return => return stack.pop().map(|v| Ok(Step::Return(v))),
        }
    }
}

/// Only comparisons of the two arguments' calendar fields. There is no
/// write, escape or other call between the getters once they are verified.
fn calendar_comparison(doc: &Doc, body: &Body, js: &Js, a: f64, b: f64) -> Option<bool> {
    let ops = doc.program(body)?;
    if body.params != 2 || body.typed() || ops.len() != 18 {
        return None;
    }
    let mut fields = 0;
    for i in 0..3 {
        let [
            Some(Op::Local(0)),
            Some(Op::Call(x, 0)),
            Some(Op::Local(1)),
            Some(Op::Call(y, 0)),
            Some(Op::StrictEq),
            Some(end),
        ] = ops.next::<6>(i * 6)
        else {
            return None;
        };
        // A false comparison must go straight to the return, possibly
        // through the next short circuit of a left-associated conjunction.
        if x != y
            || !matches!((i, end), (0, Op::JumpIfFalsyKeep(11 | 17)) | (1, Op::JumpIfFalsyKeep(17)) | (2, Op::Return))
        {
            return None;
        }
        fields |= match doc.string(x).str() {
            "getFullYear" => 1,
            "getMonth" => 2,
            "getDate" => 4,
            _ => return None,
        };
    }
    if fields != 7 {
        return None;
    }
    js.same_calendar_day(a, b)
}

/// A setter must be looked up before evaluating its argument. Only a built-in getter
/// and arithmetic on numbers can intervene here, so neither method can change.
fn shift_date(
    scope: &Scope,
    doc: &Doc,
    setter: u32,
    date: &crate::js::JsRef,
    stack: &[Value],
    ops: [Option<Op>; 5],
) -> Option<f64> {
    let [
        Some(Op::Local(src)),
        Some(Op::Call(get, 0)),
        Some(by),
        Some(op @ (Op::Add | Op::Sub)),
        Some(Op::CallHeld(call, 1)),
    ] = ops
    else {
        return None;
    };
    if call != setter || !matches!(stack.get(src as usize), Some(Value::Js(d)) if d.root() == date.root()) {
        return None;
    }
    let delta = match by {
        Op::Local(i) => match stack.get(i as usize)? {
            Value::Number(n) => *n,
            _ => return None,
        },
        Op::Number(n) => n,
        _ => return None,
    };
    let get = doc.string(get).str();
    let set = doc.string(setter).str();
    if !get.starts_with("get") || !set.starts_with("set") {
        return None;
    }
    let engine = scope.engine().ok()?;
    let js = engine.js();
    let n = js.date_method(date, get, &[])?;
    let arg = if matches!(op, Op::Add) { n + delta } else { n - delta };
    js.date_method(date, set, &[Value::Number(arg)])
}

/// `date.toLocaleString(Qt.locale(), …)` as the last call, without an object for the locale.
#[inline(never)]
fn in_system_locale(
    scope: &Rc<Scope>,
    body: &Body,
    ops: Ops,
    at: usize,
    engine: &Engine,
    date: &crate::js::JsRef,
) -> Option<Value> {
    // Only a call right after it can consume the date. In particular an overridden getTime may have effects.
    let doc = scope.ctx.doc();
    let (method, style) = match ops.next::<4>(at) {
        [Some(Op::Call(method, 1)), Some(Op::Return), ..] => (method, None),
        [Some(Op::Load(free)), Some(Op::Get(field)), Some(Op::Call(method, 2)), Some(Op::Return)] => {
            let crate::context::Found::Type(t) = scope.find(body.first + free) else { return None };
            let crate::context::TypeRef::Type(t) = t.as_ref() else { return None };
            if !std::ptr::eq(t.class, &crate::locale::LOCALE) {
                return None;
            }
            let number = *t.enum_values.get(&doc.string(field))?;
            (method, Some(Value::from(number)))
        }
        _ => return None,
    };
    crate::locale::format_system(engine, date, doc.string(method).str(), style.as_ref())
}

/// Leaves an op to the VM for good: the bytecode from the start would do it no better.
fn refuse(run: &mut Run) -> Option<Result<Step, Error>> {
    run.begun = true;
    None
}

/// Puts what an op gives in the place of its operands.
#[inline(always)]
fn give(stack: &mut Stack, operands: usize, v: Value) {
    stack.truncate(stack.len() - operands);
    stack.push(v);
}

/// What `typeof` gave, or of the comparison with a literal that follows.
fn type_name(doc: &Doc, ops: Ops, at: &mut usize, name: &'static str) -> Value {
    let [Some(Op::String(other)), Some(op @ (Op::StrictEq | Op::StrictNe | Op::Eq | Op::Ne))] = ops.next(*at) else {
        return Value::str(name);
    };
    *at += 2;
    Value::Bool((*doc.text(other) == *name) == matches!(op, Op::StrictEq | Op::Eq))
}

fn type_of(v: &Value) -> Option<&'static str> {
    Some(match v {
        Value::Undefined => "undefined",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Js(_) => return None,
        _ => "object",
    })
}

// Check for a declaration before resolving a name. Looking up a singleton,
// script or global can itself run code.
fn local_member(scope: &Rc<Scope>, name: u32) -> Option<(Obj, Member)> {
    let atom = scope.ctx.doc().free_atom(name);
    let o = scope.obj.upgrade()?;
    if atom.str().starts_with(char::is_uppercase) || o.ty().any_member(atom).is_none() {
        return None;
    }
    let crate::context::Found::Scope(m) = scope.find(name) else { return None };
    Some((o, m))
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Js(r) => r.truthy(),
        _ => v.truthy(),
    }
}

fn index(scope: &Scope, o: &Value, key: &Value) -> Option<Value> {
    if let Value::Live(b) = o {
        return index(scope, &b.now(), key);
    }
    let at = |n: f64, len: usize| (n >= 0.0 && n.fract() == 0.0 && n < len as f64).then_some(n as usize);
    match (o, key) {
        (Value::Js(r), Value::String(s)) => scope.engine().ok()?.js().read_data(r, s),
        (Value::Js(r), Value::Number(n)) => {
            let index = at(*n, u32::MAX as usize)?;
            scope.engine().ok()?.js().array_item(r, index as u32)
        }
        (Value::List(l), Value::Number(n)) => Some(match at(*n, l.len()) {
            // What ended reads as `null`, also in an array.
            Some(i) => Value::object(l.get(i).filter(|o| !o.is_destroyed())),
            None => Value::Undefined,
        }),
        (Value::Array(a), Value::Number(n)) => match at(*n, a.len()) {
            Some(i) => Some(match &a[i] {
                Value::Object(o) if o.is_destroyed() => Value::Null,
                v => v.clone(),
            }),
            None => Some(Value::Undefined),
        },
        (Value::Object(_) | Value::Type(_), Value::String(s)) => get(&scope.ctx, o, crate::atom::Atom::new(s)),
        _ => None,
    }
}

/// `undefined` for a name that nothing gives an object: not its type, not what was added to it, and not JavaScript.
/// One in upper case may be a type or an enum.
fn missing(o: &Obj, name: crate::atom::Atom) -> Option<Value> {
    if o.is_destroyed() || o.ty().any_member(name).is_some() {
        return None;
    }
    let key = name.str();
    let absent = key.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && !matches!(name, crate::atom::known::DESTROY | crate::atom::known::TO_STRING)
        && (crate::models::delegates::is_row(o)
            || !o.ty().singleton && o.lookup(name).is_none() && o.added(name).is_none())
        && o.engine().js().absent_field(o, key);
    absent.then_some(Value::Undefined)
}

/// `Style.Side.Left` of the object of a singleton, which also stands for its type.
fn enum_of(o: &Obj, name: Atom, member: Atom) -> Option<i32> {
    if o.is_class(&crate::builtin::QT) || o.ty().any_member(name).is_some() || o.ty().enum_value(name).is_some() {
        return None;
    }
    let n = o.ty().enums_by_name().enums.get(&name)?.get(member)?;
    let is = o.lookup(name).is_none() && o.engine().class_named(name.str()).is_none_or(|c| c.attached.is_none());
    is.then_some(n)
}

fn get(ctx: &Ctx, o: &Value, name: crate::atom::Atom) -> Option<Value> {
    match o {
        Value::Object(obj) => property(ctx, obj, name).or_else(|| missing(obj, name)),
        Value::Type(t) => t.get(name),
        Value::Array(a) if name == crate::atom::known::LENGTH => Some(Value::from(a.len())),
        Value::List(l) if name == crate::atom::known::LENGTH => Some(Value::from(l.len())),
        Value::Live(b) => get(ctx, &b.now(), name),
        Value::Font(_) if matches!(name, crate::atom::known::FEATURES | crate::atom::known::AXES) => None,
        Value::String(s) if *name.str() == *"length" => {
            let is_ascii = match ctx.doc().engine() {
                Ok(e) if s.len() >= crate::texts::LONG => e.js().is_ascii(s),
                _ => s.is_ascii(),
            };
            Some(Value::Number(if is_ascii { s.len() } else { s.encode_utf16().count() } as f64))
        }
        _ => crate::valuetype::get(o, name),
    }
}

/// What a method of a string gives, for the arguments of most calls.
fn string_method(js: &Js, text: &Rc<str>, name: &str, args: &[Value]) -> Option<Value> {
    if let [Value::String(part)] = args {
        match name {
            "startsWith" => return Some(Value::Bool(text.starts_with(&**part))),
            "endsWith" => return Some(Value::Bool(text.ends_with(&**part))),
            "includes" => return Some(Value::Bool(text.contains(&**part))),
            "indexOf" if text.is_empty() => return Some(Value::Number(-1.)),
            "indexOf" if js.is_ascii(text) => return Some(Value::Number(text.find(&**part).map_or(-1., |i| i as f64))),
            _ => {}
        }
    }
    if let ("replace", [Value::String(old), Value::String(new)]) = (name, args)
        && !new.contains('$')
    {
        return Some(if text.contains(&**old) {
            Value::from(text.replacen(&**old, new, 1))
        } else {
            text.clone().into()
        });
    }
    if matches!(name, "charAt" | "charCodeAt" | "slice" | "substring")
        && args.iter().all(|v| matches!(v, Value::Number(_)))
        && js.is_ascii(text)
    {
        // Each byte is a unit. `NaN` counts as 0.
        let len = text.len() as f64;
        let at = |i: usize| match args.get(i) {
            Some(Value::Number(n)) if n.is_nan() => Some(0.),
            Some(Value::Number(n)) => Some(n.trunc()),
            _ => None,
        };
        let first = at(0).unwrap_or(0.);
        let (from, to) = match name {
            "charCodeAt" => {
                let unit = if first < 0. || first >= len { f64::NAN } else { text.as_bytes()[first as usize].into() };
                return Some(Value::Number(unit));
            }
            "charAt" if first < 0. || first >= len => (0., 0.),
            "charAt" => (first, first + 1.),
            "slice" => {
                let place = |n: f64| if n < 0. { (len + n).max(0.) } else { n.min(len) };
                (place(first), place(at(1).unwrap_or(len)))
            }
            _ => {
                let (a, b) = (first.clamp(0., len), at(1).unwrap_or(len).clamp(0., len));
                (a.min(b), a.max(b))
            }
        };
        if from == 0. && to == len {
            return Some(Value::String(text.clone()));
        }
        return Some(Value::from(text.get(from as usize..to as usize).unwrap_or_default()));
    }
    let text: Option<Rc<str>> = match (name, args) {
        ("trim", []) => {
            // What JavaScript takes for white space.
            let part = text.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}');
            Some(if part.len() == text.len() { text.clone() } else { part.into() })
        }
        ("toUpperCase", []) => Some(text.to_uppercase().into()),
        ("toLowerCase", []) => Some(text.to_lowercase().into()),
        ("charAt", [Value::Number(index)]) if index.is_finite() => {
            let i = index.trunc();
            if i < 0. || i >= text.len() as f64 {
                return Some("".into());
            }
            // JS returns one UTF-16 unit, even inside a surrogate pair.
            // A Rust string cannot hold that result. Leave it to the VM.
            match text.encode_utf16().nth(i as usize) {
                None => Some("".into()),
                Some(unit) => Some(Rc::from(&*char::from_u32(u32::from(unit))?.encode_utf8(&mut [0; 4]))),
            }
        }
        _ => None,
    };
    text.map(Value::String)
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => Some(v.number()),
        _ => None,
    }
}

fn concat(v: &Value) -> Option<Rc<str>> {
    match v {
        Value::Undefined
        | Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Url(_)
        | Value::Color(_) => Some(v.text()),
        Value::Live(b) => concat(&b.now()),
        _ => None,
    }
}

fn arith(stack: &mut Stack, f: impl Fn(f64, f64) -> f64) -> Option<()> {
    let [.., a, b] = &stack[..] else { return None };
    let n = f(num(a)?, num(b)?);
    give(stack, 2, Value::Number(n));
    Some(())
}

fn compare(stack: &mut Stack, ops: Ops, at: &mut usize, f: impl Fn(std::cmp::Ordering) -> bool) -> Option<()> {
    let [.., a, b] = &stack[..] else { return None };
    let r = match (a, b) {
        // By UTF-16 units, as JavaScript compares. The orders differ only past the surrogates.
        (Value::String(x), Value::String(y)) => {
            f(if x.is_ascii() || y.is_ascii() { x.cmp(y) } else { x.encode_utf16().cmp(y.encode_utf16()) })
        }
        _ => num(a)?.partial_cmp(&num(b)?).is_some_and(f),
    };
    stack.truncate(stack.len() - 2);
    decide(stack, ops, at, r);
    Some(())
}

/// Goes on with the outcome of a comparison. Mostly a jump is all that waits for it.
#[inline(always)]
fn decide(stack: &mut Stack, ops: Ops, at: &mut usize, is: bool) {
    let (to, keeps) = match ops.get(*at) {
        Some(Op::JumpIfFalse(to)) => ((!is).then_some(to), false),
        Some(Op::JumpIfFalsyKeep(to)) => ((!is).then_some(to), true),
        Some(Op::JumpIfTruthyKeep(to)) => (is.then_some(to), true),
        _ => return stack.push(Value::Bool(is)),
    };
    let Some(to) = to else {
        *at += 1;
        return;
    };
    if keeps {
        stack.push(Value::Bool(is));
    }
    *at = to as usize;
}

/// Check for a strict comparison before decoding a possible literal after a local.
#[inline(always)]
fn is_literal(doc: &Doc, ops: Ops, at: usize, v: &Value, literal: impl FnOnce() -> Option<Op>) -> Option<bool> {
    let Some(op @ (Op::StrictEq | Op::StrictNe)) = ops.get(at) else { return None };
    let eq = match (literal()?, v) {
        // It can stand for a value of any kind.
        (_, Value::Live(_)) => return None,
        (Op::String(i), Value::String(s)) => **s == *doc.text(i),
        (Op::Number(n), Value::Number(x)) => *x == n,
        (Op::Bool(b), Value::Bool(x)) => *x == b,
        (Op::Null, Value::Null) | (Op::Undefined, Value::Undefined) => true,
        (Op::String(_) | Op::Number(_) | Op::Bool(_) | Op::Null | Op::Undefined, _) => false,
        _ => return None,
    };
    Some(eq == matches!(op, Op::StrictEq))
}

fn keep(stack: &mut Stack, at: &mut usize, to: u32, f: impl Fn(&Value) -> bool) -> Option<()> {
    if f(stack.last()?) {
        *at = to as usize;
    } else {
        stack.pop();
    }
    Some(())
}

fn strict_eq(a: &Value, b: &Value) -> Option<bool> {
    Some(match (a, b) {
        (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Object(x), Value::Object(y)) => x == y,
        (Value::Live(x), Value::Live(y)) if Rc::ptr_eq(x, y) => true,
        (Value::Live(x), y) if !matches!(x.now(), Value::Array(_)) => return strict_eq(&x.now(), y),
        (x, Value::Live(y)) if !matches!(y.now(), Value::Array(_)) => return strict_eq(x, &y.now()),
        (x, y) if is_plain(x) || is_plain(y) => false,
        (x, y) if is_field_value(x) && is_field_value(y) => x.same(y),
        _ => return None,
    })
}

/// Primitives and objects of the engine, which equal nothing of another kind.
fn is_plain(v: &Value) -> bool {
    matches!(
        v,
        Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)
    )
}

/// Colours, fonts and the like, which JavaScript compares by what they hold.
fn is_field_value(v: &Value) -> bool {
    !is_plain(v)
        && !matches!(
            v,
            Value::Js(_) | Value::Live(_) | Value::Array(_) | Value::Date(_) | Value::List(_) | Value::Type(_)
        )
}

fn loose_eq(a: &Value, b: &Value) -> Option<bool> {
    match (a, b) {
        (Value::Undefined | Value::Null, Value::Undefined | Value::Null) => Some(true),
        (Value::Undefined | Value::Null, _) | (_, Value::Undefined | Value::Null) => Some(false),
        (
            Value::Number(_) | Value::Bool(_) | Value::String(_),
            Value::Number(_) | Value::Bool(_) | Value::String(_),
        ) if std::mem::discriminant(a) != std::mem::discriminant(b) => Some(num(a)? == num(b)?),
        // An object with a primitive compares as a string or a number.
        _ if matches!(a, Value::Bool(_) | Value::Number(_) | Value::String(_))
            != matches!(b, Value::Bool(_) | Value::Number(_) | Value::String(_)) =>
        {
            None
        }
        _ => strict_eq(a, b),
    }
}
