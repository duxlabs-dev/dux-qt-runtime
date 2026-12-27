//! QML documents, from source to a [`unit::Unit`] the engine instantiates.
//!
//! [`compile`] does all of it for one document or script, [`cache::load`] only if no earlier run did. [`native`] says what the programs of [`unit::Native`] mean.

mod ast;
mod block;
pub mod cache;
mod codegen;
mod diagnostic;
mod encoding;
mod js;
mod lexer;
mod lower;
mod module;
pub mod native;
mod parser;
mod program;
pub mod unit;

pub use cache::{load, load_all};
pub use diagnostic::Diagnostic;
pub use encoding::Word;
pub use lower::handled;

use diagnostic::Error;
use unit::{Tree, Unit};

/// Compiles a document, or a script when `url` ends in `.js` or `.mjs`. Reports every error it finds, by position.
///
/// `url` names the file in errors, and its last part is the context of `qsTr`.
pub fn compile(url: &str, source: &str) -> Result<Unit, Vec<Diagnostic>> {
    tree(url, source, None).map(|t| Unit::from(&t))
}

/// A watch scan owns its bytes, so a parser position can never be paired with a different file.
pub struct Scan {
    source: String,
    header: lower::Header,
    start: Option<Start>,
}

enum Start {
    Qml(parser::Start),
    Script(usize),
    Module(module::Module),
}

impl Scan {
    pub fn new(url: &str, source: String) -> Self {
        let mut lower = lower::Lowering::new(url, &source);
        let start = if source.len() > (u32::MAX / 2) as usize {
            None
        } else if is_module(url, &source) {
            module::analyze(&source).ok().map(|module| {
                for (path, _) in &module.imports {
                    lower.unit.imports.push(unit::Import {
                        kind: unit::ImportKind::Script(path.as_str().into()),
                        version: None,
                        alias: None,
                        pos: Default::default(),
                    });
                }
                Start::Module(module)
            })
        } else if url.ends_with(".js") {
            Some(Start::Script(lower.script_header()))
        } else {
            let mut parser = parser::Parser::new(&source);
            lower.document(&parser.header());
            parser.start().map(Start::Qml)
        };
        // On malformed headers keep the ordinary diagnostic path, including the order of errors.
        let start = start.filter(|_| lower.errors.is_empty());
        let header = lower.header();
        Self { source, header, start }
    }

    pub fn imports(&self) -> &[unit::Import] {
        &self.header.unit.imports
    }

    pub fn load(self, cache: Option<&std::path::Path>) -> cache::Loaded {
        let Self { source, header, start } = self;
        let url = header.unit.url.clone();
        let make = || tree(&url, &source, start.map(|s| (s, header))).map(|t| Unit::from(&t));
        match cache {
            Some(dir) => cache::load_with(&url, &source, dir, make),
            None => make().map(std::sync::Arc::new),
        }
    }
}

fn is_module(url: &str, source: &str) -> bool {
    url.ends_with(".mjs") || url.ends_with(".js") && module::is_module(source)
}

fn tree(url: &str, source: &str, resume: Option<(Start, lower::Header)>) -> Result<Tree, Vec<Diagnostic>> {
    if source.len() > (u32::MAX / 2) as usize {
        return Err(vec![Diagnostic { url: url.into(), pos: unit::Pos::default(), message: "File too large".into() }]);
    }
    let mut lowering = lower::Lowering::new(url, source);
    let mut prefix = String::new();
    let mut errors = Vec::new();
    match resume {
        Some((Start::Module(analysis), _)) => prefix = lowering.module_file(Ok(analysis)),
        None if is_module(url, source) => prefix = lowering.module_file(module::analyze(source)),
        Some((Start::Script(at), h)) => {
            lowering.resume(h);
            lowering.script_body(at);
        }
        None if url.ends_with(".js") => {
            let at = lowering.script_header();
            lowering.script_body(at);
        }
        qml => {
            let resumed = qml.is_some();
            let (document, parse_errors, breaks) = if let Some((Start::Qml(start), h)) = qml {
                lowering.resume(h);
                parser::Parser::resume(source, start)
            } else {
                parser::Parser::new(source).parse()
            };
            if breaks {
                let source = parser::escape_string_breaks(source);
                return tree(url, &source, None);
            }
            errors = parse_errors;
            let too_deep = |e: &Error| e.message == lexer::TOO_DEEP;
            if errors.iter().any(too_deep) {
                // Its scripts would overflow the stack in oxc.
                errors.retain(too_deep);
            } else if resumed {
                lowering.body(&document);
            } else {
                lowering.document(&document);
            }
        }
    }
    let (mut unit, code, lines, more) = lowering.into_parts();
    errors.extend(more);
    if errors.is_empty() {
        unit.code = codegen::generate(&unit, &code, source, &prefix)?.into();
        return Ok(unit);
    }
    errors.sort_by_key(|e| e.at);
    let diagnostic = |e: Error| Diagnostic { url: unit.url.clone(), pos: lines.pos(e.at), message: e.message };
    Err(errors.into_iter().map(diagnostic).collect())
}
