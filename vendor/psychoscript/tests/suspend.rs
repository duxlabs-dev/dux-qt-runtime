#![cfg(feature = "compiler")]
//! Scripts that wait for a host call while the host goes on.
use psychoscript::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct Host {
    waiting: RefCell<Vec<Waiting>>,
    log: RefCell<Vec<String>>,
}

const WAIT: u64 = 0;
const LOG: u64 = 1;
const FAIL: u64 = 2;
const NEST: u64 = 3;

struct Calls(Rc<Host>);
impl HostClass for Calls {
    fn callable(&self) -> bool {
        true
    }
    fn call<'a>(&self, ctx: &mut HostCtx<'a>, which: u64, args: Args<'a>) -> Result<Val<'a>, Val<'a>> {
        match which {
            LOG => {
                let text = ctx.format_val(args.get(0));
                self.0.log.borrow_mut().push(text);
                return Ok(Val::undefined());
            }
            // Calls a function whose result it needs.
            NEST => return ctx.call(args.get(0), Val::undefined(), &[]),
            _ => {}
        }
        let mut waiting = self.0.waiting.borrow_mut();
        let Some(w) = ctx.suspend() else {
            return Ok(ctx.string("refused"));
        };
        assert!(ctx.suspend().is_none(), "a call waits once");
        if which == FAIL {
            return Err(ctx.type_error("failed"));
        }
        waiting.push(w);
        Ok(ctx.string("ignored"))
    }
}

struct Case {
    session: SharedSession,
    host: Rc<Host>,
}

impl Case {
    fn new() -> Self {
        let session = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap().shared();
        let host = Rc::<Host>::default();
        let class = Calls(host.clone());
        session
            .with(|c| {
                let id = c.register_host_class(class).unwrap();
                for (name, which) in [("wait", WAIT), ("log", LOG), ("fail", FAIL), ("nest", NEST)] {
                    let f = c.host_object(id, which).unwrap();
                    c.set_global(name, f).unwrap();
                }
            })
            .unwrap();
        Self { session, host }
    }

    /// Runs the body of a function whose result nobody uses.
    fn run(&self, body: &str) -> Result<(), String> {
        self.enter(body, true)
    }

    fn enter(&self, body: &str, detached: bool) -> Result<(), String> {
        let source = format!("return function() {{ {body} }}");
        self.session
            .with(|c| {
                let f = c.eval_module(&source, "case.js").unwrap_or_else(|e| panic!("{}", c.format_val(e)));
                let this = Val::undefined();
                let r = if detached { c.call_detached(f, this, &[]).map(|_| ()) } else { c.call(f, this, &[]).map(|_| ()) };
                r.map_err(|e| c.format_val(e))
            })
            .unwrap()
    }

    fn resume(&self, value: f64) -> Option<Result<(), String>> {
        let w = self.host.waiting.borrow_mut().remove(0);
        self.go_on(&w, |_| Ok(Val::num(value)))
    }

    fn go_on(
        &self,
        w: &Waiting,
        outcome: impl for<'a> FnOnce(&mut HostCtx<'a>) -> Result<Val<'a>, Val<'a>>,
    ) -> Option<Result<(), String>> {
        self.session
            .with(|c| {
                let outcome = outcome(c);
                let r = c.resume(w, outcome)?;
                Some(r.outcome.map(|_| ()).map_err(|e| c.format_val(e)))
            })
            .unwrap()
    }

    fn collect(&self) {
        self.session.with_session(|s| s.collect_garbage()).unwrap();
    }

    fn log(&self) -> String {
        self.host.log.borrow_mut().drain(..).collect::<Vec<_>>().join(" ")
    }

    fn waiting(&self) -> usize {
        self.host.waiting.borrow().len()
    }
}

#[test]
fn goes_on_with_the_result_where_it_stopped() {
    let c = Case::new();
    c.run("let a = { n: 1 }; function f(x) { const r = 10 + wait(x, 2, 3) * 2; log(r); return r } log(f(a) + a.n); log('end')")
        .unwrap();
    assert_eq!(c.log(), "");
    c.collect();
    assert_eq!(c.resume(5.0), Some(Ok(())));
    assert_eq!(c.log(), "20 21 end");
    c.run("log([...[1, 2], wait(...[1, 2])].join())").unwrap();
    c.resume(3.0);
    assert_eq!(c.log(), "1,2,3");
}

#[test]
fn waits_again_and_in_loops_with_handlers() {
    let c = Case::new();
    c.run("for (const i of [1, 2, 3]) { try { log(i + wait()) } finally { log('f' + i) } }").unwrap();
    for n in [10.0, 20.0, 30.0] {
        c.collect();
        assert_eq!(c.waiting(), 1);
        c.resume(n).unwrap().unwrap();
    }
    assert_eq!(c.log(), "11 f1 22 f2 33 f3");
    assert_eq!(c.waiting(), 0);
}

#[test]
fn an_error_is_thrown_where_it_waits() {
    let c = Case::new();
    let fail = |c: &Case| {
        let w = c.host.waiting.borrow_mut().remove(0);
        c.go_on(&w, |ctx| Err(ctx.type_error("no")))
    };
    c.run("try { wait() } catch (e) { log(e.message) } log(wait())").unwrap();
    assert_eq!(fail(&c), Some(Ok(())));
    assert_eq!(c.log(), "no");
    let thrown = fail(&c).unwrap().unwrap_err();
    assert!(thrown.contains("no"), "{thrown}");
    c.run("try { fail() } catch (e) { log(e.message) } log(wait())").unwrap();
    assert_eq!(c.log(), "failed");
    c.resume(1.0).unwrap().unwrap();
    assert_eq!(c.log(), "1");
}

#[test]
fn others_run_and_wait_meanwhile_in_any_order() {
    let c = Case::new();
    for i in 0..3 {
        c.run(&format!("globalThis.n = {i}; const own = {i}; log(`${{own}}:${{wait()}}:${{n}}`)")).unwrap();
    }
    c.enter("log('second')", false).unwrap();
    let last = c.host.waiting.borrow_mut().pop().unwrap();
    assert_eq!(c.go_on(&last, |_| Ok(Val::num(9.0))), Some(Ok(())));
    c.resume(7.0);
    c.resume(8.0);
    assert_eq!(c.log(), "second 2:9:2 0:7:2 1:8:2");
}

#[test]
fn one_goes_on_from_within_another_call() {
    let c = Case::new();
    c.run("log('a' + wait()); log('b' + wait())").unwrap();
    let handle = c.session.handle();
    let w = c.host.waiting.borrow_mut().remove(0);
    c.session
        .with(|ctx| {
            let resume = ctx
                .local_fn("resume", move |ctx, _| {
                    let r = ctx.with_reentry(|| handle.with(|ctx| ctx.resume(&w, Ok(Val::num(1.0))).is_some()));
                    Ok(Val::bool(r.unwrap()))
                })
                .unwrap();
            ctx.set_global("resume", resume).unwrap();
        })
        .unwrap();
    c.enter("log(resume()); log(resume())", false).unwrap();
    assert_eq!(c.log(), "a1 true false");
    c.resume(2.0);
    assert_eq!(c.log(), "b2");
}

#[test]
fn only_what_can_be_left_waits() {
    let c = Case::new();
    c.enter("log(wait())", false).unwrap();
    c.run("nest(() => log(wait()))").unwrap();
    c.run("log([1].map(wait)[0])").unwrap();
    c.run("log(Reflect.apply(wait, null, []))").unwrap();
    c.run("log(`${{ toString: wait }}`)").unwrap();
    assert_eq!(c.log(), "refused refused refused refused refused");
    assert_eq!(c.waiting(), 0);
    c.run("nest(() => 0); [4].forEach(x => log(x + wait()))").unwrap();
    c.resume(1.0).unwrap().unwrap();
    assert_eq!(c.log(), "5");
}

#[test]
fn an_async_function_waits_as_for_a_promise() {
    let c = Case::new();
    c.enter("(async () => wait() + 1)().then(log); log('first')", false).unwrap();
    c.collect();
    assert_eq!(c.log(), "first");
    c.resume(1.0).unwrap().unwrap();
    assert_eq!(c.log(), "2");
    c.run("Promise.resolve(3).then(x => log(x + wait()))").unwrap();
    c.collect();
    c.resume(1.0).unwrap().unwrap();
    assert_eq!(c.log(), "4");
}

#[test]
fn generators_wait_with_the_function_that_runs_them() {
    let c = Case::new();
    c.run("function* g() { yield wait(); yield 2 } log([...g()].join())").unwrap();
    c.collect();
    c.resume(1.0).unwrap().unwrap();
    assert_eq!(c.log(), "1,2");
}

#[test]
fn a_dropped_wait_lets_its_frames_go() {
    let c = Case::new();
    c.run("const big = new Array(200000).fill(1.5); wait(); log(big.length)").unwrap();
    c.collect();
    let held = c.session.with_session(|s| s.heap_bytes()).unwrap();
    c.host.waiting.borrow_mut().clear();
    c.session.with(|_| ()).unwrap();
    c.collect();
    let after = c.session.with_session(|s| s.heap_bytes()).unwrap();
    assert!(held > after + 1_000_000, "{held} {after}");
    assert_eq!(c.log(), "");
    c.run("log(wait())").unwrap();
    c.resume(1.0).unwrap().unwrap();
    assert_eq!(c.log(), "1");
}

#[test]
fn forgotten_scripts_and_other_sessions_stay_silent() {
    let c = Case::new();
    c.run("wait(); log('no')").unwrap();
    c.session.with(|ctx| ctx.forget_waiting()).unwrap();
    assert_eq!(c.resume(1.0), None);
    let other = Case::new();
    other.run("wait(); log('other')").unwrap();
    c.run("wait(); log('own')").unwrap();
    let foreign = other.host.waiting.borrow_mut().remove(0);
    assert_eq!(c.go_on(&foreign, |_| Ok(Val::num(0.0))), None);
    c.resume(1.0).unwrap().unwrap();
    assert_eq!((c.log(), other.log()), ("own".into(), String::new()));
}

#[test]
fn the_session_may_end_first() {
    let c = Case::new();
    c.run("wait(); log('no')").unwrap();
    let (handle, host) = (c.session.handle(), c.host.clone());
    drop(c);
    assert!(handle.with(|_| ()).is_err());
    host.waiting.borrow_mut().clear();
    assert!(host.log.borrow().is_empty());
}

#[test]
fn waiting_costs_no_native_stack() {
    let run = || {
        let c = Case::new();
        c.enter("globalThis.deep = n => n ? deep(n - 1) + 1 : wait()", false).unwrap();
        for _ in 0..2000 {
            c.run("log(deep(20))").unwrap();
        }
        // Each has the whole budget again when it goes on.
        c.run("wait(); const down = n => n ? nest(() => down(n - 1)) : 'deep'; log(down(20))").unwrap();
        for _ in 0..2001 {
            c.resume(1.0).unwrap().unwrap();
        }
        let log = c.log();
        assert!(log.ends_with("21 deep"), "{}", &log[log.len() - 20..]);
        c.run("wait(); const down = () => nest(down); try { down() } catch (e) { log(e.name) }").unwrap();
        c.resume(1.0).unwrap().unwrap();
        assert_eq!(c.log(), "RangeError");
    };
    std::thread::Builder::new().stack_size(4 << 20).spawn(run).unwrap().join().unwrap();
}
