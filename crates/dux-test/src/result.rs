//! `TestResult`: what `TestCase` and `SignalSpy` need of the engine, and of the report.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use dux_engine::builtin::QT_OBJECT;
pub use dux_engine::coerce::arg as argument;
use dux_engine::{Engine, Error, Native, Obj, SigId, Value, class};
use dux_quick::{backing, item, polish, scene, window};

use crate::picture;
use crate::report::{After, Compared};
use crate::session::Session;
use crate::{FOLDER, URI};

type R = Result<Value, Error>;

/// What a failed check throws, to leave the test.
const STOP: &str = "QtQuickTest::fail";

class! {
    pub RESULT "TestResult": QT_OBJECT, mod result {
        state: |_| Rc::new(TestResult);
        props {
            FAILED "failed": Ty::Bool, flag::READONLY | flag::COMPUTED;
            SKIPPED "skipped": Ty::Bool, flag::READONLY | flag::COMPUTED;
            WINDOW_SHOWN "windowShown": Ty::Bool, flag::READONLY;
        }
        methods {
            "place" => |o, _| Ok(caller(o).into());
            "stop" => |_, _| Err(Error::new(STOP));
            "caught" => caught;
            "check" => check;
            "fail" => |o, a| { say(o, a, |s, text, place| s.report.fail(text, place)); done() };
            "skip" => |o, a| { say(o, a, |s, text, place| s.report.skip(text, place)); done() };
            "warn" => |o, a| { say(o, a, |s, text, place| s.report.warn(text, place)); done() };
            "expect" => |o, a| {
                session(o).report.expect(&text(a, 0), &text(a, 1), a.get(2).is_some_and(Value::truthy));
                done()
            };
            "called" => |o, _| { session(o).report.called(); done() };
            "ignore" => |o, a| { session(o).report.ignore(argument(a, 0)); done() };
            "forbid" => |o, a| { session(o).report.forbid(argument(a, 0)); done() };
            "enter" => |o, a| { session(o).report.enter(&text(a, 0), &text(a, 1), &text(a, 2)); done() };
            "leave" => |o, _| Ok(session(o).report.leave().into());
            "abandon" => |o, _| { session(o).report.abandon(); done() };
            "measured" => |o, a| {
                session(o).report.measured(argument(a, 0).number(), argument(a, 1).number());
                done()
            };
            "isWanted" => |o, a| {
                let tag = argument(a, 2);
                let tag = tag.as_str().map(|t| &**t);
                Ok(session(o).report.is_wanted(&text(a, 0), &text(a, 1), tag).into())
            };
            "listed" => listed;
            "join" => |o, a| {
                if let Some(case) = argument(a, 0).as_object() {
                    session(o).join(&case);
                }
                done()
            };
            "offer" => |o, a| {
                if let Some(case) = argument(a, 0).as_object() {
                    session(o).offer(&case);
                }
                done()
            };
            "finished" => |o, _| { session(o).finished(o.engine()); done() };
            "wait" => |o, a| { wait(o, argument(a, 0).number())?; done() };
            "sleep" => |_, a| { std::thread::sleep(milliseconds(argument(a, 0).number())); done() };
            "waitForFrame" => wait_for_frame;
            "isPolishScheduled" => is_polish_scheduled;
            "destroy" => |_, a| {
                if let Some(o) = argument(a, 0).as_object() {
                    o.destroy();
                }
                done()
            };
            "findChild" => |_, a| {
                let found = argument(a, 0).as_object().and_then(|o| find(&o, &text(a, 1)));
                Ok(Value::object(found))
            };
            "grab" => |o, a| picture::grab(o.engine(), &argument(a, 0));
            "kind" => |o, a| Ok(kind(o.engine(), &argument(a, 0)).into());
            "sameValue" => |_, a| Ok(same_value(&argument(a, 0), &argument(a, 1)).into());
            "nearColor" => |_, a| Ok(near_color(&argument(a, 0), &argument(a, 1), argument(a, 2).number()).into());
        }
        enums { "RunMode" { RepeatUntilValidMeasurement = 0, RunOnce = 1 } }
    }
}

struct TestResult;

impl Native for TestResult {
    fn begin(&self, o: &Obj) {
        let session = session(o);
        o.set_quiet(result::WINDOW_SHOWN, session.is_shown());
        if !session.is_shown() {
            session.follow(o);
        }
    }

    fn read(&self, o: &Obj, slot: usize) -> Value {
        let report = &session(o).report;
        match slot {
            result::FAILED => report.is_failed().into(),
            result::SKIPPED => report.is_skipped().into(),
            _ => Value::Undefined,
        }
    }
}

pub fn register(e: &Engine) {
    e.register(URI, &[], &[("TestResult", &RESULT)]);
}

fn done() -> R {
    Ok(Value::Undefined)
}

pub fn session(o: &Obj) -> Rc<Session> {
    Session::of(o.engine())
}

fn text(a: &[Value], i: usize) -> Rc<str> {
    argument(a, i).text()
}

fn milliseconds(ms: f64) -> Duration {
    Duration::from_millis(ms.max(0.0) as u64)
}

/// The line of the test that called a function of ours.
fn caller(o: &Obj) -> String {
    o.engine().script_places().into_iter().find(|p| !p.starts_with(FOLDER)).unwrap_or_default()
}

fn say(o: &Obj, a: &[Value], how: impl Fn(&Session, &str, &str)) {
    let (session, text, place) = (session(o), text(a, 0), text(a, 1));
    let was_failed = session.report.is_failed();
    how(&session, &text, &place);
    warn_of_failure(o, &session, was_failed, &text, &place);
}

/// A config that runs a case has no report to read, only its log.
fn warn_of_failure(o: &Obj, session: &Session, was_failed: bool, text: &str, place: &str) {
    if session.report.is_silent() && session.report.is_failed() && !was_failed {
        o.engine().warn(&Error::new(format!("{place}: {text}")));
    }
}

fn check(o: &Obj, a: &[Value]) -> R {
    let session = session(o);
    let was_failed = session.report.is_failed();
    let (message, place, actual, expected) = (text(a, 1), text(a, 2), text(a, 3), text(a, 4));
    let compared = (a.len() > 3).then_some(Compared { actual: &actual, expected: &expected });
    let after = session.report.check(argument(a, 0).truthy(), &message, &place, compared);
    warn_of_failure(o, &session, was_failed, &message, &place);
    Ok((after == After::GoesOn).into())
}

fn caught(o: &Obj, a: &[Value]) -> R {
    let thrown = argument(a, 0);
    let js = o.engine().js();
    let Value::Js(error) = &thrown else {
        say(o, &[format!("Uncaught exception: {}", thrown.text()).into(), "".into()], |s, t, p| s.report.fail(t, p));
        return done();
    };
    let message = js.get(error, "message").text();
    if *message == *STOP {
        return done();
    }
    let place = format!("{}:{}", js.get(error, "fileName").text(), js.get(error, "lineNumber").text());
    say(o, &[format!("Uncaught exception: {message}").into(), place.into()], |s, t, p| s.report.fail(t, p));
    done()
}

/// Names the functions of a case instead of running them, when that was asked for.
fn listed(o: &Obj, a: &[Value]) -> R {
    let Value::Js(names) = argument(a, 1) else { return Ok(false.into()) };
    let (report, case) = (session(o).report.clone(), text(a, 0));
    let names = o.engine().js().entries(&names);
    Ok(names.iter().filter(|(_, name)| report.list(&case, &name.text())).count().gt(&0).into())
}

/// Has the code that called wait, while everything else goes on.
pub fn wait(o: &Obj, ms: f64) -> Result<(), Error> {
    let Some(waiting) = o.engine().suspend() else {
        return Err(Error::new("A test can't wait inside a function whose result a binding or a native type needs"));
    };
    o.engine().after(milliseconds(ms), move || waiting.resume(Ok(Value::Undefined)));
    Ok(())
}

fn after_rendering(window: &Obj) -> Option<SigId> {
    if window.is_class(&window::WINDOW) {
        return Some(window::window::AFTER_RENDERING);
    }
    window.is_class(&backing::BACKING).then_some(backing::backing::AFTER_RENDERING)
}

fn wait_for_frame(o: &Obj, a: &[Value]) -> R {
    let target = argument(a, 0).as_object();
    let is_item = target.as_ref().is_some_and(item::is_item);
    let window = if is_item { target.and_then(|t| scene::of(&t)?.window_object()) } else { target };
    let Some(window) = window else { return Ok(false.into()) };
    let Some(drawn) = after_rendering(&window) else {
        return Err(Error::new("TypeError: waitForRendering requires an Item or Window type"));
    };
    let Some(waiting) = o.engine().suspend() else {
        return Err(Error::new("A test can't wait here for a frame"));
    };
    let waiting = Rc::new(RefCell::new(Some(waiting)));
    let first = waiting.clone();
    let heard = window.on(drawn, move |_, _| {
        if let Some(w) = first.take() {
            w.resume(Ok(true.into()));
        }
    });
    o.engine().after(milliseconds(argument(a, 1).number()), move || {
        window.disconnect(heard);
        if let Some(w) = waiting.take() {
            w.resume(Ok(false.into()));
        }
    });
    done()
}

fn is_polish_scheduled(_: &Obj, a: &[Value]) -> R {
    fn any(o: &Obj) -> bool {
        polish::is_requested(o) || item::children(o).iter().any(any)
    }
    let Some(o) = argument(a, 0).as_object() else { return Ok(false.into()) };
    if item::is_item(&o) {
        return Ok(polish::is_requested(&o).into());
    }
    Ok(window::scene_of(&o).is_some_and(|s| any(s.content())).into())
}

/// By name, among the items in it and the objects it owns.
fn find(o: &Obj, name: &str) -> Option<Obj> {
    let mut below = if item::is_item(o) { item::children(o) } else { Vec::new() };
    let is_elsewhere = |c: &Obj| !item::is_item(c) || item::parent_item(c).as_ref() != Some(o);
    below.extend(o.owned_children().into_iter().filter(is_elsewhere));
    let named = |c: &&Obj| c.get_named("objectName").is_some_and(|n| *n.text() == *name);
    below.iter().find(named).cloned().or_else(|| below.iter().find_map(|c| find(c, name)))
}

fn kind(e: &Engine, v: &Value) -> &'static str {
    match v {
        Value::Undefined => "undefined",
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Url(_) => "url",
        Value::Color(_) => "color",
        Value::Date(_) => "date",
        Value::List(_) | Value::Array(_) => "array",
        Value::Object(_) | Value::Type(_) => "identity",
        Value::Vec3(_) => "vector3d",
        Value::Js(_) if e.js().is_function(v) => "function",
        Value::Js(r) if e.js().is_array(r) => "array",
        Value::Js(r) if e.js().date(r).is_some() => "date",
        Value::Js(r) if e.js().is_regexp(r) => "regexp",
        Value::Js(_) => "object",
        _ => "value",
    }
}

fn numbers(v: &Value) -> Option<Vec<f64>> {
    let wide = |all: &[f32]| Some(all.iter().map(|n| f64::from(*n)).collect());
    match v {
        Value::Point(p) => Some(vec![p.x, p.y]),
        Value::Size(s) => Some(vec![s.w, s.h]),
        Value::Rect(r) => Some(vec![r.x, r.y, r.w, r.h]),
        Value::Vec2(v) => wide(v),
        Value::Vec3(v) => wide(v),
        Value::Vec4(v) | Value::Quat(v) => wide(v),
        Value::Matrix(m) => wide(&**m),
        Value::Color(c) => wide(&[c.r, c.g, c.b, c.a]),
        _ => None,
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    if std::mem::discriminant(a) != std::mem::discriminant(b) {
        return false;
    }
    match (numbers(a), numbers(b)) {
        (Some(a), Some(b)) => a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= 1e-5),
        _ => a.same(b),
    }
}

/// In steps of a channel, of which there are 255.
fn near_color(a: &Value, b: &Value, delta: f64) -> bool {
    let channels = |v: &Value| {
        let color = v.as_color().or_else(|| dux_engine::color::parse(&v.text()))?;
        numbers(&Value::Color(color))
    };
    let Some((a, b)) = channels(a).zip(channels(b)) else { return false };
    a.iter().zip(&b).all(|(a, b)| ((a * 255.0).round() - (b * 255.0).round()).abs() <= delta)
}
