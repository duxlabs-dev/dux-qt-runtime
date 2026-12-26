//! Bytecode for the functions of a unit.

use psychoscript::{FunctionBody, FunctionSpec, Resolution, compile_functions, compile_script};

use crate::ast::ScriptKind;
use crate::diagnostic::Diagnostic;
use crate::lower::Code;
use crate::unit::{FunctionKind, Pos, REPLACED, Tree};

/// Compiles all functions into one module, [`Tree::code`]. `code` has where they are in `source`.
///
/// `prefix` is what a module starts with.
pub(crate) fn generate(unit: &Tree, code: &[Code], source: &str, prefix: &str) -> Result<Vec<u8>, Vec<Diagnostic>> {
    let mut first = Vec::with_capacity(unit.functions.len());
    let mut slots = 0;
    for function in &unit.functions {
        first.push(slots);
        slots += function.free.len();
    }
    let resolve = |function: usize, name: &str| {
        let position = unit.functions[function].free.iter().position(|f| &*f.name == name);
        // All free names are known; one that isn't would be a mistake here, and is reported.
        position.map_or(Resolution::Reject, |p| Resolution::HostSlot((first[function] + p) as u32))
    };
    let compiled = if unit.script.as_ref().is_some_and(|s| s.module.is_some()) {
        let mut edits = vec![(0..0, prefix)];
        edits.extend(code[0].edits.iter().map(|e| (e.start as usize..e.end as usize, &*e.text)));
        let spec = FunctionSpec {
            body: FunctionBody::Statements,
            is_generator: true,
            sloppy: false,
            edits: &edits,
            ..FunctionSpec::expression("", 0..source.len())
        };
        compile_functions(&unit.url, source, &[spec], resolve)
    } else if unit.script.is_some() {
        // The lines before the script, `.pragma` and the like, are no JavaScript.
        let start = code[0].script.start as usize;
        let blank: String = source[..start].bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }).collect();
        let edits: Vec<_> = code[0].edits.iter().map(|e| (e.start as usize..e.end as usize, &*e.text)).collect();
        let declared = unit.functions.iter().filter(|f| f.kind == FunctionKind::Declared);
        let declared: Vec<&str> = declared.map(|f| &*f.name).collect();
        compile_script(&unit.url, &(blank + &source[start..]), &edits, true, (&declared, REPLACED), resolve)
    } else {
        let edits: Vec<Vec<_>> = code
            .iter()
            .map(|c| c.edits.iter().map(|e| (e.start as usize..e.end as usize, &*e.text)).collect())
            .collect();
        let specs: Vec<_> = code
            .iter()
            .zip(&unit.functions)
            .zip(&edits)
            .map(|((code, function), edits)| {
                let mut span = code.script.start as usize..code.script.end as usize;
                let body = match (function.kind, code.script.kind) {
                    (FunctionKind::Method | FunctionKind::HandlerFunction, _) => FunctionBody::Function,
                    (_, ScriptKind::Expression) => FunctionBody::Expression,
                    (_, ScriptKind::Block) => {
                        span = span.start + 1..span.end - 1;
                        FunctionBody::Statements
                    }
                    _ => FunctionBody::Statements,
                };
                FunctionSpec { body, edits, ..FunctionSpec::expression(&code.name, span) }
            })
            .collect();
        compile_functions(&unit.url, source, &specs, resolve)
    };
    compiled.map(|c| c.to_bytes()).map_err(|errors| {
        let diagnostic = |e: psychoscript::Diagnostic| {
            let (line, column) = e.location.unwrap_or_default();
            let message = e.message_lossy();
            let message = message.lines().next().unwrap_or("").trim_start_matches("SyntaxError: ");
            let message = message.trim_end_matches(" Code must be plain JavaScript written as a program body.");
            Diagnostic { url: unit.url.clone(), pos: Pos { line, column }, message: message.to_owned() }
        };
        errors.into_iter().map(diagnostic).collect()
    })
}
