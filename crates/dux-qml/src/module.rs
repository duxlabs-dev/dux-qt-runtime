//! JavaScript modules, the `.mjs` files.
//!
//! A module is compiled as one generator function. It first yields an object with an accessor for each export, then
//! runs the module, so that modules which import each other see each other's exports. What the module imports is read
//! from the other module's namespace, under a name of its own, `$1`, `$2` and so on, wherever it is used.

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_span::{GetSpan, SourceType, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use crate::diagnostic::Error;
use crate::js::{Edit, join_arrows, message};

/// The variable of `export default`.
const DEFAULT: &str = "$default";

#[derive(Default)]
pub(crate) struct Module {
    /// Paths of the imported modules, in order.
    pub imports: Vec<(String, u32)>,
    /// Names the module needs, by the number of the import.
    pub needs: Vec<(u32, String)>,
    /// The imports of `export * from`.
    pub stars: Vec<u32>,
    pub exports: Vec<String>,
    /// What makes a script of it.
    pub edits: Vec<Edit>,
    /// The statement to put in front.
    pub prefix: String,
}

/// The name of an import inside the module.
pub(crate) fn alias(import: u32) -> String {
    format!("${}", import + 1)
}

struct Rewriter<'t> {
    text: &'t str,
    scoping: &'t Scoping,
    module: Module,
    /// What to read instead of an imported name.
    imported: FxHashMap<SymbolId, String>,
    /// Name and what to read for it.
    exports: Vec<(String, String)>,
    /// How many functions around.
    depth: u32,
    error: Option<Error>,
}

fn parse<'a>(allocator: &'a Allocator, text: &'a str) -> (Result<Program<'a>, Error>, &'a str, Vec<Edit>) {
    join_arrows(allocator, text, |text| {
        let parsed = Parser::new(allocator, text, SourceType::mjs()).parse();
        match parsed.diagnostics.errors().next() {
            Some(d) => Err(message(d, text, 0)),
            None => Ok(parsed.program),
        }
    })
}

pub(crate) fn analyze(text: &str) -> Result<Module, Error> {
    let allocator = Allocator::default();
    let (program, text, breaks) = parse(&allocator, text);
    let program = program?;
    let semantic = SemanticBuilder::new().build(&program).semantic;
    let mut r = Rewriter {
        text,
        scoping: semantic.scoping(),
        module: Module { edits: breaks, ..Module::default() },
        imported: FxHashMap::default(),
        exports: Vec::new(),
        depth: 0,
        error: None,
    };
    for s in &program.body {
        if let Statement::ImportDeclaration(d) = s {
            r.import(d);
        }
    }
    r.visit_program(&program);
    match r.error {
        Some(e) => Err(e),
        None => Ok(r.finish()),
    }
}

/// Whether a text has imports or exports.
pub(crate) fn is_module(text: &str) -> bool {
    let allocator = Allocator::default();
    let program = parse(&allocator, text).0;
    program.is_ok_and(|p| p.body.iter().any(|s| s.is_module_declaration()))
}

fn member(import: u32, name: &str) -> String {
    format!("{}[{name:?}]", alias(import))
}

impl Rewriter<'_> {
    fn edit(&mut self, start: u32, end: u32, text: impl Into<String>) {
        self.module.edits.push(Edit { start, end, text: text.into() });
    }

    fn from(&mut self, source: &StringLiteral) -> u32 {
        let path = source.value.as_str().unwrap_or_default();
        let known = self.module.imports.iter().position(|(p, _)| p == path);
        known.unwrap_or_else(|| {
            self.module.imports.push((path.to_owned(), source.span.start));
            self.module.imports.len() - 1
        }) as u32
    }

    fn need(&mut self, import: u32, name: &str) -> String {
        self.module.needs.push((import, name.to_owned()));
        member(import, name)
    }

    fn import(&mut self, d: &ImportDeclaration) {
        let from = self.from(&d.source);
        for s in d.specifiers.iter().flatten() {
            let (local, read) = match s {
                ImportDeclarationSpecifier::ImportSpecifier(s) => (&s.local, self.need(from, &s.imported.name())),
                ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => (&s.local, self.need(from, "default")),
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => (&s.local, alias(from)),
            };
            if let Some(symbol) = local.symbol_id.get() {
                self.imported.insert(symbol, read);
            }
        }
    }

    fn read(&self, it: &IdentifierReference) -> Option<&String> {
        let symbol = self.scoping.get_reference(it.reference_id.get()?).symbol_id()?;
        self.imported.get(&symbol)
    }

    /// A function that is called without an object must not get the namespace as its `this`.
    fn callee(&mut self, callee: &Expression) -> bool {
        let Expression::Identifier(it) = callee else { return false };
        let Some(read) = self.read(it) else { return false };
        let text = format!("(0,{read})");
        self.edit(it.span.start, it.span.end, text);
        true
    }

    fn remove(&mut self, span: Span) {
        // What follows keeps its line.
        let lines = self.text[span.start as usize..span.end as usize].matches('\n').count();
        self.edit(span.start, span.end, "\n".repeat(lines) + ";");
    }

    fn finish(mut self) -> Module {
        self.exports.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
        let mut prefix = String::from("yield {");
        for (name, read) in &self.exports {
            prefix.push_str(&format!("get [{name:?}](){{return {read}}},"));
        }
        prefix.push_str("};");
        self.module.prefix = prefix;
        self.module.exports = self.exports.into_iter().map(|e| e.0).collect();
        self.module.edits.sort_by_key(|e| e.start);
        self.module
    }
}

/// The names a declaration declares.
#[derive(Default)]
struct Declared(Vec<String>);

impl<'a> Visit<'a> for Declared {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.0.push(it.name.to_string());
    }

    // A default value has names of its own.
    fn visit_expression(&mut self, _: &Expression<'a>) {}
}

impl<'a> Visit<'a> for Rewriter<'_> {
    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        self.remove(it.span);
    }

    fn visit_export_all_declaration(&mut self, it: &ExportAllDeclaration<'a>) {
        let from = self.from(&it.source);
        match &it.exported {
            Some(name) => self.exports.push((name.name().to_string(), alias(from))),
            None => self.module.stars.push(from),
        }
        self.remove(it.span);
    }

    fn visit_export_from_declaration(&mut self, it: &ExportFromDeclaration<'a>) {
        let from = self.from(&it.source);
        for s in &it.specifiers {
            let read = self.need(from, &s.local.name());
            self.exports.push((s.exported.name().to_string(), read));
        }
        self.remove(it.span);
    }

    fn visit_export_named_declaration(&mut self, it: &ExportNamedDeclaration<'a>) {
        for s in &it.specifiers {
            let local = match &s.local {
                ModuleExportName::IdentifierReference(r) => self.read(r).cloned(),
                _ => None,
            };
            let local = local.unwrap_or_else(|| s.local.name().to_string());
            self.exports.push((s.exported.name().to_string(), local));
        }
        self.remove(it.span);
    }

    fn visit_export_declaration(&mut self, it: &ExportDeclaration<'a>) {
        let mut declared = Declared::default();
        match &it.declaration {
            Declaration::VariableDeclaration(d) => {
                d.declarations.iter().for_each(|d| declared.visit_binding_pattern(&d.id));
            }
            other => declared.0.extend(other.id().map(|id| id.name.to_string())),
        }
        self.exports.extend(declared.0.into_iter().map(|n| (n.clone(), n)));
        self.edit(it.span.start, it.declaration.span().start, "");
        self.visit_declaration(&it.declaration);
    }

    fn visit_export_default_declaration(&mut self, it: &ExportDefaultDeclaration<'a>) {
        let value = it.declaration.span();
        let named = match &it.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(f) => f.id.as_ref(),
            ExportDefaultDeclarationKind::ClassDeclaration(c) => c.id.as_ref(),
            _ => None,
        };
        if let Some(id) = named {
            self.exports.push(("default".into(), id.name.to_string()));
            self.edit(it.span.start, value.start, "");
        } else {
            self.exports.push(("default".into(), DEFAULT.into()));
            // As a member, a function without a name gets the one it has as an export.
            self.edit(it.span.start, value.start, format!("var {DEFAULT}=({{default:"));
        }
        walk::walk_export_default_declaration(self, it);
        if named.is_none() {
            self.edit(value.end, it.span.end, "}).default;");
        }
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.depth += 1;
        walk::walk_function(self, it, flags);
        self.depth -= 1;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.depth += 1;
        walk::walk_arrow_function_expression(self, it);
        self.depth -= 1;
    }

    fn visit_await_expression(&mut self, it: &AwaitExpression<'a>) {
        // Qt's modules can't wait.
        if self.depth == 0 && self.error.is_none() {
            self.error = Some(Error::new(it.argument.span().start, "Expected token `;'"));
        }
        walk::walk_await_expression(self, it);
    }

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        if it.shorthand
            && let Expression::Identifier(id) = &it.value
            && let Some(read) = self.read(id).cloned()
        {
            self.edit(it.span.end, it.span.end, format!(":{read}"));
            return;
        }
        walk::walk_object_property(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if !self.callee(&it.callee) {
            self.visit_expression(&it.callee);
        }
        self.visit_arguments(&it.arguments);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        if !self.callee(&it.tag) {
            self.visit_expression(&it.tag);
        }
        self.visit_template_literal(&it.quasi);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if let Some(read) = self.read(it).cloned() {
            self.edit(it.span.start, it.span.end, read);
        }
    }
}
