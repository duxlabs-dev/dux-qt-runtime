//! A native program gives what the bytecode of the same function does, or gives up before it called anything.
#![no_main]

use std::cell::RefCell;
use std::fmt::Write;

use dux_fuzz::expressions::{Choices, Env, NAMES, PRELUDE, expression, show};
use dux_qml::native::run;
use dux_qml::unit::{Bound, Tree};
use libfuzzer_sys::fuzz_target;
use psychoscript::{CompiledFunctions, HostCtx, LiveSession, ProgramOptions, Root, Runtime, ScopeHost, Val};

struct Bytes<'a>(&'a [u8]);

impl Choices for Bytes<'_> {
    fn below(&mut self, n: usize) -> usize {
        let Some((&first, rest)) = self.0.split_first() else { return 0 };
        self.0 = rest;
        usize::from(first) % n
    }
}

struct Scope {
    names: Vec<String>,
    env: Root,
}

impl ScopeHost for Scope {
    fn scope_get<'a>(&self, ctx: &mut HostCtx<'a>, _: u32, _: u64, slot: u32) -> Result<Val<'a>, Val<'a>> {
        let name = &self.names[slot as usize];
        let env = ctx.get_root(self.env).unwrap();
        let value = ctx.get(env, name)?;
        if value.is_undefined() && name != "undefined" && name != "u" {
            return Err(ctx.error(&format!("{name} is not defined")));
        }
        Ok(value)
    }

    fn scope_set<'a>(&self, _: &mut HostCtx<'a>, _: u32, _: u64, _: u32, _: Val<'a>) -> Result<(), Val<'a>> {
        unreachable!("no expression assigns")
    }
}

/// Runs bytecode, for some units: what it loads stays with it.
struct Engine {
    session: LiveSession,
    env: Root,
    units: u32,
}

impl Engine {
    const UNITS: u32 = 200;

    fn new() -> Self {
        let mut program = String::from(PRELUDE);
        for (name, value) in NAMES {
            let _ = writeln!(program, "const {name} = {value};");
        }
        let names: Vec<_> = NAMES.iter().map(|(name, _)| *name).collect();
        let _ = write!(
            program,
            "return {{ T, U, $as, first, fail, refused, Qt, o, p, attempt, Math, {} }}",
            names.join(", ")
        );
        let mut session = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap();
        let env = session.enter(|ctx| {
            let env = ctx.eval_module(&program, "env.js").unwrap();
            ctx.root(env).unwrap()
        });
        Self { session, env: env.unwrap(), units: 0 }
    }

    fn run(&mut self, unit: &Tree) -> String {
        self.units += 1;
        let (env, id) = (self.env, self.units);
        let names = unit.functions.iter().flat_map(|f| f.free.iter().map(|f| f.name.to_string())).collect();
        let functions = CompiledFunctions::from_bytes(&unit.code).unwrap();
        let result = self.session.enter(|ctx| {
            ctx.set_scope_host(Scope { names, env }).unwrap();
            let set = ctx.load_functions(&functions, id).unwrap();
            let env = ctx.get_root(env).unwrap();
            let function = ctx.function_value(&set, 0, 0).unwrap();
            let attempt = ctx.get(env, "attempt").unwrap();
            let shown = ctx.call(attempt, env, &[function]).unwrap();
            ctx.with_str(shown, str::to_owned).unwrap()
        });
        result.unwrap()
    }
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
}

fn by_bytecode(unit: &Tree) -> String {
    ENGINE.with_borrow_mut(|engine| {
        if engine.as_ref().is_some_and(|e| e.units >= Engine::UNITS) {
            *engine = None;
        }
        engine.get_or_insert_with(Engine::new).run(unit)
    })
}

fuzz_target!(|data: &[u8]| {
    let mut text = (String::new(), String::new());
    expression(&mut Bytes(data), 4, &mut text);
    let source = format!("Item {{ a: ({})\n}}", text.0);
    let unit = dux_qml::compile("Test.qml", &source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
    let unit = unit.tree().expect("a unit can be read");
    let Bound::Script(function) = unit.objects[0].bindings[0].value else { return };
    let function = &unit.functions[function as usize];
    let Some(native) = &function.native else { return };
    let env = Env::new(function);
    let value = match run(native, &env) {
        Some(Ok(value)) => show(&value),
        Some(Err(())) => "throws".into(),
        None => return assert_eq!(env.calls(), 0, "gave up after a call: {source}"),
    };
    assert_eq!(format!("{value} {}", env.calls()), by_bytecode(&unit), "{source}");
});
