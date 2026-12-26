//! `HostCtx::site` names the frames that an error's `stack` names, in any program that calls `probe()`.
#![no_main]

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use psychoscript::{ProgramOptions, Runtime, Val};

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime::make().limits(dux_fuzz::limits()));

/// V8's `Error.stackTraceLimit`, which psychoscript has too.
const LINES: usize = 10;

// The header of a stack is the program's to change, unless this is frozen.
const PROBE: &str = "const E = Error; Object.freeze(E.prototype); return host => () => host(new E().stack)";

type Site = (u32, u32);

/// `file:line:column` of a line, whose function can have any name.
fn position(line: &str) -> &str {
    let line = line.trim_start().trim_start_matches("at ");
    match line.strip_suffix(')') {
        Some(named) => named.rsplit('(').next().unwrap_or(named),
        None => line,
    }
}

#[derive(Default)]
struct Seen {
    texts: HashMap<Site, String>,
    sites: HashMap<(u32, String), Site>,
}

impl Seen {
    fn compare(&mut self, stack: &str, sites: &[Site]) {
        let lines: Vec<&str> = stack.lines().skip(1).collect();
        assert!(lines.len() >= sites.len().min(LINES), "{} frames in\n{stack}", sites.len());
        // The innermost is where the probe calls the host, after it made the error.
        for (line, &site) in lines.iter().zip(sites).skip(1) {
            let text = position(line).to_owned();
            assert_eq!(*self.texts.entry(site).or_insert_with(|| text.clone()), text, "{site:?} in\n{stack}");
            let same = *self.sites.entry((site.0, text)).or_insert(site);
            assert_eq!(same, site, "one position in\n{stack}");
        }
    }
}

fuzz_target!(|source: &str| {
    let source = source.replace("return ", "return probe(), ");
    let mut session = RUNTIME.live_session("undefined;", &ProgramOptions::new()).expect("an empty program starts");
    _ = session.enter(|ctx| {
        let seen = RefCell::new(Seen::default());
        let host = ctx.local_fn("host", move |ctx, args| {
            let stack = ctx.text(args.get(0)).map(|text| text.into_owned()).unwrap_or_default();
            let sites: Vec<Site> = (0..=LINES).map_while(|skip| ctx.site(skip)).collect();
            // Not on a deep stack, which this walks to its end.
            assert!(sites.len() > LINES || ctx.site(usize::MAX).is_none());
            seen.borrow_mut().compare(&stack, &sites);
            Ok(Val::undefined())
        });
        let (Ok(host), Ok(make)) = (host, ctx.eval_module(PROBE, "probe.js")) else { return };
        let Ok(probe) = ctx.call(make, Val::undefined(), &[host]) else { return };
        if ctx.set_global("probe", probe).is_ok() {
            _ = ctx.eval_module(&source, "case.js");
        }
    });
});
