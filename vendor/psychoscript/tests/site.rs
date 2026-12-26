//! `HostCtx::site` tells call sites apart as an error's `stack` does.

#![cfg(feature = "compiler")]

use std::cell::RefCell;
use std::rc::Rc;

use psychoscript::{ProgramOptions, Runtime, Val};

type Frame = (String, (u32, u32));

/// Runs `code`, whose `probe()` notes each frame outside of it: where the stack says it is, and its site.
fn probed(code: &str) -> Vec<Vec<Frame>> {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let noted = calls.clone();
    let options = ProgramOptions::new();
    let mut session = Runtime::make().live_session("undefined;", &options).unwrap();
    let ran = session.enter(|ctx| {
        let host = ctx.local_fn("host", move |ctx, args| {
            let stack = ctx.text(args.get(0)).unwrap().into_owned();
            let outside = stack.lines().skip(1).enumerate();
            let frames = outside.filter(|(_, line)| !line.starts_with("async "));
            let frame = |(i, line): (usize, &str)| (line.to_owned(), ctx.site(i + 1).expect("a site for each line"));
            noted.borrow_mut().push(frames.map(frame).collect());
            Ok(Val::undefined())
        });
        let make = "return host => () => host(new Error().stack)";
        let make = ctx.eval_module(make, "probe.js").unwrap();
        let probe = ctx.call(make, Val::undefined(), &[host.unwrap()]).unwrap();
        ctx.set_global("probe", probe).unwrap();
        ctx.eval_module(code, "case.js").unwrap();
    });
    ran.unwrap();
    calls.take()
}

/// A stack names a function and a line, so each call of a case has a line of its own.
#[test]
fn sites_are_equal_where_the_stack_names_one_place() {
    for (code, calls) in [
        ("probe();\nprobe();\nfor (let i = 0; i < 3; i++) probe()", 5),
        ("function f(n) { probe();\nif (n) f(n - 1);\nprobe() } f(4)", 10),
        ("[3, 1, 2].map(x =>\nprobe());\n'ab'.replace(/a/, () =>\nprobe())", 4),
        ("const o = { get a() { probe(); return 1 }, toString() { probe(); return '' } };\no.a +\n`${o}`", 2),
        ("class A { x = probe();\nconstructor() {\nprobe() } }\nclass B extends A {}\nnew B();\nnew A()", 4),
        ("async function f() { probe();\nawait null;\nprobe() }\nf()", 2),
    ] {
        let seen = probed(code);
        assert_eq!(seen.len(), calls, "{code}");
        let frames: Vec<&Frame> = seen.iter().flatten().collect();
        assert!(frames.len() >= calls, "{code}: {seen:?}");
        for (place, site) in &frames {
            for (other_place, other_site) in &frames {
                assert_eq!(place == other_place, site == other_site, "{code}: {place}, {other_place}");
            }
        }
    }
}
