//! JavaScript in a document: parses scripts with oxc and finds out what the unit says of them.
//!
//! QML adds two things to JavaScript, type annotations of functions and `value as Type`. TypeScript's parser reads
//! both. A script with either is parsed as TypeScript once, to rewrite it into JavaScript.

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{Visit, walk};
use oxc_diagnostics::OxcDiagnostic;
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_span::{GetSpan, SourceType, Span};

use crate::ast::{Script, ScriptKind};
use crate::diagnostic::Error;
use crate::native;
use crate::unit::{AS, Name, Native};

const TYPED_DEFAULT: &str = "Type annotations on default parameters are not supported.";

/// A replacement in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub start: u32,
    pub end: u32,
    pub text: String,
}

/// What a value is when it needs no function.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Literal {
    Bool(bool),
    Number(f64),
    String(String),
    Null,
    Undefined,
    Translation { context: Option<String>, text: String, comment: String, plural: i32, id: bool },
}

#[derive(Debug, Default)]
pub(crate) struct Analysis {
    pub literal: Option<Literal>,
    pub name: String,
    /// The script is itself a function, which a handler can be.
    pub is_function: bool,
    pub params: Vec<(String, Option<String>)>,
    pub returns: Option<String>,
    pub is_generator: bool,
    /// Name and whether it is written, in order of first use.
    pub free: Vec<(String, bool)>,
    pub uses_arguments: bool,
    pub gives_function: bool,
    /// See [`crate::unit::Function::gives_nothing`].
    pub gives_nothing: bool,
    pub native: Option<Native>,
    /// See [`crate::unit::Function::places`].
    pub places: Vec<(u32, u32)>,
    #[cfg(feature = "profile-qml")]
    pub rejection: &'static str,
    /// Top-level declarations, of a file.
    pub members: Vec<String>,
    /// See [`crate::unit::Script::uses_this`].
    pub uses_this: bool,
    /// Top-level functions of a library that have a program.
    pub functions: Vec<Declared>,
    pub edits: Vec<Edit>,
}

/// A function declared in a script file.
#[derive(Debug)]
pub(crate) struct Declared {
    pub name: String,
    pub params: Vec<String>,
    pub start: u32,
    /// Every name in its program that isn't its own: globals, and what the file declares.
    pub free: Vec<String>,
    pub native: Native,
    pub places: Vec<(u32, u32)>,
}

/// What kind of value a script gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Binding,
    Handler,
    Method,
    File,
}

pub(crate) struct Analyzer {
    allocator: Allocator,
    /// `Math`, `Qt` and the like are what they always are: no import takes the name of one.
    pub globals: bool,
    /// Of a file: there is one instance of it for all.
    pub library: bool,
}

pub(crate) fn message(d: &OxcDiagnostic, text: &str, offset: u32) -> Error {
    let at = d.labels.first().map_or(0, |l| l.offset());
    let rest = text.get(at as usize..).unwrap_or("");
    let message = d.message.as_ref();
    let expected = message.strip_prefix("Expected `").and_then(|m| m.split('`').next());
    if message.starts_with("Expected a semicolon") {
        let at = at + (rest.len() - rest.trim_start().len()) as u32;
        return Error::new(offset + at, "Expected token `;'");
    }
    let message = if let Some(token) = expected {
        format!("Expected token `{token}'")
    } else if message == "Unexpected token" {
        let mut chars = rest.chars();
        match chars.next() {
            None => "Unexpected end of script".into(),
            Some(c) if crate::lexer::is_ident_start(c) => {
                let end = rest.find(|c| !crate::lexer::is_ident_part(c)).unwrap_or(rest.len());
                format!("Unexpected token `{}'", &rest[..end])
            }
            Some(c) => format!("Unexpected token `{c}'"),
        }
    } else {
        message.trim_end_matches('.').to_owned()
    };
    Error::new(offset + at, message)
}

fn parse<'a>(allocator: &'a Allocator, text: &'a str, kind: ScriptKind, ty: SourceType) -> Result<Program<'a>, Error> {
    let options = ParseOptions { allow_return_outside_function: true, ..ParseOptions::default() };
    let parser = Parser::new(allocator, text, ty).with_options(options);
    if kind == ScriptKind::Expression {
        let expression = parser.parse_expression().map_err(|d| match d.first() {
            Some(d) => message(d, text, 0),
            None => Error::new(0, "Syntax error"),
        })?;
        let builder = AstBuilder::new(allocator);
        let span = Span::new(0, text.len() as u32);
        let statement = Statement::new_expression_statement(span, expression, &builder);
        let body = oxc_allocator::Vec::from_value_in(statement, &allocator);
        let empty = || oxc_allocator::Vec::new_in(&allocator);
        let comments = oxc_allocator::Vec::new_in(&allocator);
        return Ok(Program::new(span, ty, text, comments, None, empty(), body, &builder));
    }
    let parsed = parser.parse();
    if let Some(d) = parsed.diagnostics.errors().next() {
        return Err(message(d, text, 0));
    }
    if parsed.fatal_error {
        return Err(Error::new(0, "Syntax error"));
    }
    Ok(parsed.program)
}

/// Parses a text, with spaces for each line break before `=>`, which Qt accepts. Gives the text that was parsed, where
/// all else is at its place, and the changes.
pub(crate) fn join_arrows<'a, T>(
    allocator: &'a Allocator,
    mut text: &'a str,
    parse: impl Fn(&'a str) -> Result<T, Error>,
) -> (Result<T, Error>, &'a str, Vec<Edit>) {
    let mut breaks = Vec::new();
    loop {
        let result = parse(text);
        let Some(edit) = result.as_ref().err().and_then(|e| break_before_arrow(text, e)) else {
            return (result, text, breaks);
        };
        text = allocator.alloc_str(&apply(text, std::slice::from_ref(&edit)));
        breaks.push(edit);
    }
}

fn break_before_arrow(text: &str, error: &Error) -> Option<Edit> {
    let at = error.at as usize;
    if error.message != "Line terminator not permitted before arrow" || !text[at..].starts_with("=>") {
        return None;
    }
    let start = text[..at].trim_end().len();
    let has_break = text[start..at].contains(['\r', '\n', '\u{2028}', '\u{2029}']);
    has_break.then(|| Edit { start: start as u32, end: error.at, text: " ".repeat(at - start) })
}

/// Changes a script into what is compiled.
///
/// Edits are added on the way in for what goes before a node and on the way out for what goes after, so that sorting
/// them by position alone keeps those at one place in the right order.
struct Rewriter<'t> {
    text: &'t str,
    edits: Vec<Edit>,
    error: Option<Error>,
    /// The variable that takes the value of each expression statement run, while in statements where that counts.
    completion: Option<&'t str>,
}

impl<'t> Rewriter<'t> {
    fn new(text: &'t str) -> Self {
        Self { text, edits: Vec::new(), error: None, completion: None }
    }

    fn finish(mut self) -> Result<Vec<Edit>, Error> {
        if let Some(error) = self.error {
            return Err(error);
        }
        self.edits.sort_by_key(|e| e.start);
        Ok(self.edits)
    }

    fn source(&self, span: Span) -> &str {
        &self.text[span.start as usize..span.end as usize]
    }

    fn is_block(&self, body: Span) -> bool {
        self.source(body).starts_with('{')
    }

    fn edit(&mut self, start: u32, end: u32, text: impl Into<String>) {
        self.edits.push(Edit { start, end, text: text.into() });
    }

    fn insert(&mut self, at: u32, text: impl Into<String>) {
        self.edit(at, at, text);
    }

    fn refuse(&mut self, span: Span) {
        if self.error.is_none() {
            self.error = Some(Error::new(span.start, "Syntax error"));
        }
    }

    fn ty(&self, it: &TSTypeAnnotation) -> String {
        self.source(it.type_annotation.span()).split_whitespace().collect()
    }

    /// A handler written as an arrow becomes a plain function, for `this` to be the object it is called with.
    fn arrow(&mut self, it: &ArrowFunctionExpression) {
        let params = it.params.span;
        let bare = !self.source(params).starts_with('(');
        self.insert(params.start, if bare { "function(" } else { "function" });
        let mut lexer = crate::lexer::Lexer::new(self.text);
        lexer.pos = it.return_type.as_ref().map_or(params.end, |t| t.span.end) as usize;
        let mut arrow = lexer.next(false);
        while !matches!(arrow.kind, crate::lexer::Tok::Arrow | crate::lexer::Tok::Eof) {
            arrow = lexer.next(false);
        }
        self.edit(arrow.start, arrow.end, if bare { ")" } else { "" });
        if !self.is_block(it.body.span()) {
            self.insert(it.body.span().start, "{return (");
        }
    }

    /// Makes the statements give their completion value, as JavaScript defines it for `eval`.
    fn completion(&mut self, program: &Program<'_>, script: ScriptKind) {
        let Some(variable) = self.completion else { return };
        // A block's braces aren't part of the function.
        let inside = u32::from(script == ScriptKind::Block);
        self.insert(inside, format!("var {variable};"));
        self.visit_program(program);
        // On a line of its own, in case the last one ends in a comment.
        self.insert(self.text.len() as u32 - inside, format!("\n;return {variable}"));
    }

    /// A statement whose value is undefined when nothing in it gives one, whatever came before.
    fn compound(&mut self, span: Span, visit: impl FnOnce(&mut Self)) {
        let Some(variable) = self.completion else { return visit(self) };
        self.insert(span.start, format!("{{{variable}=void 0;"));
        visit(self);
        self.insert(span.end, "}");
    }

    /// Visits what has completion values of its own, or none.
    fn apart(&mut self, visit: impl FnOnce(&mut Self)) {
        let completion = self.completion.take();
        visit(self);
        self.completion = completion;
    }
}

impl<'a> Visit<'a> for Rewriter<'_> {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        match it {
            Statement::ExpressionStatement(statement) if self.completion.is_some() => {
                let variable = self.completion.unwrap_or_default();
                self.insert(statement.span.start, format!("{variable}=("));
                self.visit_expression(&statement.expression);
                // Without its semicolon, the next line would become the arguments of a call.
                let ended = self.source(statement.span).ends_with(';');
                self.insert(statement.expression.span().end, if ended { ")" } else { ");" });
            }
            Statement::IfStatement(_)
            | Statement::ForStatement(_)
            | Statement::ForInStatement(_)
            | Statement::ForOfStatement(_)
            | Statement::WhileStatement(_)
            | Statement::DoWhileStatement(_)
            | Statement::SwitchStatement(_)
            | Statement::TryStatement(_)
            | Statement::WithStatement(_) => self.compound(it.span(), |r| walk::walk_statement(r, it)),
            Statement::LabeledStatement(labeled) => {
                let mut body = &labeled.body;
                while let Statement::LabeledStatement(inner) = body {
                    body = &inner.body;
                }
                match body {
                    // `continue label` needs the label right at its loop.
                    Statement::ExpressionStatement(_) | Statement::BlockStatement(_) => self.visit_statement(body),
                    _ => self.compound(it.span(), |r| walk::walk_statement(r, body)),
                }
            }
            _ => walk::walk_statement(self, it),
        }
    }

    fn visit_try_statement(&mut self, it: &TryStatement<'a>) {
        self.visit_block_statement(&it.block);
        if let Some(handler) = &it.handler {
            self.visit_catch_clause(handler);
        }
        if let Some(finalizer) = &it.finalizer {
            self.apart(|r| r.visit_block_statement(finalizer));
        }
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.apart(|r| walk::walk_function(r, it, flags));
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.apart(|r| walk::walk_arrow_function_expression(r, it));
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.apart(|r| walk::walk_class(r, it));
    }

    fn visit_ts_type_annotation(&mut self, it: &TSTypeAnnotation<'a>) {
        // The span starts at the type or at its colon, depending on where it is.
        let before = self.text[..it.type_annotation.span().start as usize].trim_end();
        let start = if before.ends_with(':') { before.len() - 1 } else { it.span.start as usize };
        self.edit(start as u32, it.span.end, "");
    }

    fn visit_ts_as_expression(&mut self, it: &TSAsExpression<'a>) {
        self.insert(it.span.start, format!("{AS}("));
        self.visit_expression(&it.expression);
        self.edit(it.expression.span().end, it.type_annotation.span().start, ", ");
        match &it.type_annotation {
            TSType::TSTypeReference(ty) if ty.type_arguments.is_none() => {}
            // `as string` names a value type, which is no name JavaScript could look up.
            other => self.refuse(other.span()),
        }
        self.insert(it.span.end, ")");
    }

    fn visit_ts_non_null_expression(&mut self, it: &TSNonNullExpression<'a>) {
        self.refuse(it.span);
    }

    fn visit_ts_satisfies_expression(&mut self, it: &TSSatisfiesExpression<'a>) {
        self.refuse(it.span);
    }

    fn visit_ts_type_assertion(&mut self, it: &TSTypeAssertion<'a>) {
        self.refuse(it.span);
    }

    fn visit_ts_type_parameter_declaration(&mut self, it: &TSTypeParameterDeclaration<'a>) {
        self.refuse(it.span);
    }

    fn visit_ts_type_parameter_instantiation(&mut self, it: &TSTypeParameterInstantiation<'a>) {
        self.refuse(it.span);
    }

    fn visit_formal_parameter(&mut self, it: &FormalParameter<'a>) {
        if it.optional || it.accessibility.is_some() || it.readonly || it.r#override {
            self.refuse(it.span);
        }
        if it.type_annotation.is_some() && it.initializer.is_some() && self.error.is_none() {
            self.error = Some(Error::new(it.span.start, TYPED_DEFAULT));
        }
        walk::walk_formal_parameter(self, it);
    }

    fn visit_declaration(&mut self, it: &Declaration<'a>) {
        match it {
            Declaration::VariableDeclaration(_)
            | Declaration::FunctionDeclaration(_)
            | Declaration::ClassDeclaration(_) => walk::walk_declaration(self, it),
            _ => self.refuse(it.span()),
        }
    }
}

/// Whether statements can end without a `return`, having a value that isn't undefined.
fn has_completion(body: &[Statement]) -> bool {
    fn returns(statement: &Statement) -> bool {
        match statement {
            Statement::ReturnStatement(_) | Statement::ThrowStatement(_) => true,
            Statement::BlockStatement(it) => it.body.iter().any(returns),
            Statement::IfStatement(it) => returns(&it.consequent) && it.alternate.as_ref().is_some_and(returns),
            _ => false,
        }
    }
    struct Expressions(bool);
    impl<'a> Visit<'a> for Expressions {
        fn visit_expression_statement(&mut self, _: &ExpressionStatement<'a>) {
            self.0 = true;
        }
        fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
        fn visit_class(&mut self, _: &Class<'a>) {}
    }
    if body.iter().any(returns) {
        return false;
    }
    let mut expressions = Expressions(false);
    body.iter().for_each(|s| expressions.visit_statement(s));
    expressions.0
}

/// Whether the statements of a file use its own `this`.
fn uses_this(program: &Program) -> bool {
    struct Own(bool);
    impl<'a> Visit<'a> for Own {
        fn visit_this_expression(&mut self, _: &ThisExpression) {
            self.0 = true;
        }
        fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_class(&mut self, _: &Class<'a>) {}
    }
    let mut own = Own(false);
    own.visit_program(program);
    own.0
}

/// Whether no `return` of a function has a value.
fn gives_nothing(body: &FunctionBody) -> bool {
    struct Gives(bool);
    impl<'a> Visit<'a> for Gives {
        fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
            self.0 |= it.argument.is_some();
        }
        fn visit_expression(&mut self, _: &Expression<'a>) {}
        fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_class(&mut self, _: &Class<'a>) {}
    }
    let mut gives = Gives(false);
    gives.visit_function_body(body);
    !gives.0
}

/// The edits for generating code of a script, given its syntax tree with its types.
fn rewrite(text: &str, program: &Program, kind: ScriptKind, role: Role, typed: bool) -> Result<Vec<Edit>, Error> {
    let mut rewriter = Rewriter::new(text);
    let mut variable = String::from("$value");
    let statements = matches!(kind, ScriptKind::Block | ScriptKind::Statement);
    if role == Role::Binding && statements && has_completion(&program.body) {
        while text.contains(&variable) {
            variable.push('$');
        }
        rewriter = Rewriter { completion: Some(&variable), ..rewriter };
        rewriter.completion(program, kind);
        return rewriter.finish();
    }
    match function_of(program) {
        // The name would be the function itself inside of it. It is looked up like any other instead.
        Some(FunctionRef::Function(f)) if role == Role::Method => {
            if let Some(id) = &f.id {
                rewriter.edit(id.span.start, id.span.end, "");
            }
        }
        Some(FunctionRef::Arrow(f)) if role == Role::Handler => {
            rewriter.arrow(f);
            if typed {
                rewriter.visit_program(program);
            }
            if !rewriter.is_block(f.body.span()) {
                rewriter.insert(f.body.span().end, ")}");
            }
            return rewriter.finish();
        }
        _ => {}
    }
    if typed {
        rewriter.visit_program(program);
    }
    rewriter.finish()
}

/// What a TypeScript parse of a script says of its types.
#[derive(Default)]
struct Types {
    /// To JavaScript, and nothing else.
    erased: Vec<Edit>,
    /// For generating code.
    edits: Vec<Edit>,
    params: Vec<Option<String>>,
    returns: Option<String>,
}

/// Makes `var` a type TypeScript knows, without moving anything.
fn rename_var_types(text: &str) -> String {
    let mut out = text.to_owned();
    for (at, _) in text.match_indices("var") {
        let before = text[..at].trim_end();
        let after = text[at + 3..].trim_start();
        if (before.ends_with(':') || before.ends_with("list<")) && after.starts_with([',', ')', '{', '=', '>']) {
            out.replace_range(at..at + 3, "any");
        }
    }
    out
}

fn read_types(allocator: &Allocator, text: &str, kind: ScriptKind, role: Role) -> Result<Types, Error> {
    let renamed = rename_var_types(text);
    let program = parse(allocator, &renamed, kind, SourceType::ts().with_script(true))?;
    let mut rewriter = Rewriter::new(text);
    let mut types = Types::default();
    if let Some(function) = function_of(&program) {
        let (params, returns) = match function {
            FunctionRef::Function(f) => (&f.params, &f.return_type),
            FunctionRef::Arrow(f) => (&f.params, &f.return_type),
        };
        let annotations = params.items.iter().map(|p| p.type_annotation.as_ref());
        let annotations = annotations.chain(params.rest.iter().map(|_| None));
        types.params = annotations.map(|t| t.map(|t| rewriter.ty(t))).collect();
        types.returns = returns.as_ref().map(|t| rewriter.ty(t));
    }
    rewriter.visit_program(&program);
    types.erased = rewriter.finish()?;
    types.edits = rewrite(text, &program, kind, role, true)?;
    Ok(types)
}

pub(crate) fn apply(text: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut from = 0;
    for edit in edits {
        out.push_str(&text[from..edit.start as usize]);
        out.push_str(&edit.text);
        from = edit.end as usize;
    }
    out.push_str(&text[from..]);
    out
}

/// Where an offset in the edited text was before the edits.
fn offset_before(edits: &[Edit], at: u32) -> u32 {
    let (mut from, mut moved) = (0, 0);
    for edit in edits {
        // In the edited text.
        let start = moved + (edit.start - from);
        if at < start {
            break;
        }
        let end = start + edit.text.len() as u32;
        if at < end {
            return edit.start;
        }
        (from, moved) = (edit.end, end);
    }
    from + (at - moved)
}

enum FunctionRef<'p, 'a> {
    Function(&'p Function<'a>),
    Arrow(&'p ArrowFunctionExpression<'a>),
}

/// The function a program consists of.
fn function_of<'p, 'a>(program: &'p Program<'a>) -> Option<FunctionRef<'p, 'a>> {
    let [statement] = &program.body[..] else { return None };
    match statement {
        Statement::FunctionDeclaration(f) => Some(FunctionRef::Function(f)),
        Statement::ExpressionStatement(it) => match &it.expression {
            Expression::FunctionExpression(f) => Some(FunctionRef::Function(f)),
            Expression::ArrowFunctionExpression(f) => Some(FunctionRef::Arrow(f)),
            _ => None,
        },
        _ => None,
    }
}

impl Analyzer {
    pub fn new() -> Self {
        Self { allocator: Allocator::default(), globals: true, library: false }
    }

    /// Reads a script of `source`. Offsets in what it returns are the source's.
    pub fn analyze(
        &mut self,
        source: &str,
        script: Script,
        role: Role,
        intern: &mut dyn FnMut(&str) -> Name,
    ) -> Result<Analysis, Error> {
        self.allocator.reset();
        let allocator = &self.allocator;
        let text = &source[script.start as usize..script.end as usize];
        let in_source = |mut e: Error| {
            e.at += script.start;
            e
        };
        // `class` and generators' names aside, all of JavaScript's syntax here is the sloppy mode's.
        let js = SourceType::script();
        let mut types = Types::default();
        let (rewritten, parsed);
        let (result, text, breaks) = join_arrows(allocator, text, |t| parse(allocator, t, script.kind, js));
        match result {
            Ok(p) => parsed = p,
            Err(plain) if role == Role::File => return Err(in_source(plain)),
            Err(plain) => {
                types = match read_types(allocator, text, script.kind, role) {
                    Ok(types) if !types.erased.is_empty() => types,
                    Ok(_) => return Err(in_source(plain)),
                    // Whichever got further knows better what is wrong.
                    Err(typed) => {
                        let is_better = typed.at > plain.at || typed.message == TYPED_DEFAULT;
                        return Err(in_source(if is_better { typed } else { plain }));
                    }
                };
                rewritten = apply(text, &types.erased);
                parsed = parse(allocator, &rewritten, script.kind, js).map_err(|e| {
                    // Not where it is in the source, but close.
                    in_source(Error::new(e.at.min(text.len() as u32), e.message))
                })?;
            }
        }
        let program = &parsed;

        let mut analysis = Analysis::default();
        if script.kind == ScriptKind::Expression && role != Role::Method {
            analysis.literal = expression_of(program).and_then(literal);
            if analysis.literal.is_some() {
                return Ok(analysis);
            }
        }

        let semantic = SemanticBuilder::new().with_check_syntax_error(true).with_build_nodes(true).build(program);
        if let Some(d) = semantic.diagnostics.errors().next() {
            return Err(in_source(message(d, text, 0)));
        }
        let scoping = semantic.semantic.scoping();
        let method = (role == Role::Method).then(|| function_of(program)).flatten();
        self.names(scoping, method.as_ref(), &mut analysis);

        if (role == Role::Method || (role == Role::Handler && script.kind == ScriptKind::Expression))
            && let Some(function) = function_of(program)
        {
            analysis.is_function = true;
            describe(&function, &types, &mut analysis);
        }
        analysis.gives_function = role == Role::Binding && function_of(program).is_some();
        if role == Role::File {
            let mut members: Vec<_> = scoping
                .get_bindings(scoping.root_scope_id())
                .iter()
                .map(|(name, &symbol)| (scoping.symbol_span(symbol).start, name.to_string()))
                .collect();
            members.sort_unstable();
            analysis.members = members.into_iter().map(|(_, name)| name).collect();
            analysis.uses_this = uses_this(program);
            if self.library && self.globals {
                analysis.functions = declared(program, scoping, script.start, intern);
            }
        }
        let compiled = if !self.globals {
            Err("shadowed globals")
        } else if role == Role::File {
            Err("script")
        } else if analysis.uses_arguments {
            Err("arguments")
        } else if role != Role::Method
            && (analysis.returns.is_some() || analysis.params.iter().any(|(_, ty)| ty.is_some()))
        {
            Err("handler annotation")
        } else {
            let free = &analysis.free;
            let position = |name: &str| free.iter().position(|(n, _)| n == name).map(|i| i as u32);
            if analysis.is_function {
                match function_of(program) {
                    Some(FunctionRef::Function(f)) if !f.generator && !f.r#async => {
                        native::compile::function(&f.params, f.body.as_deref(), None, &position, intern)
                    }
                    Some(FunctionRef::Arrow(f)) if !f.r#async => {
                        let body = match &f.body {
                            ArrowFunctionBody::FunctionBody(b) => Some(&**b),
                            _ => None,
                        };
                        native::compile::function(&f.params, body, f.body.as_expression(), &position, intern)
                    }
                    _ => Err("async or generator"),
                }
            } else {
                match &program.body[..] {
                    [Statement::ExpressionStatement(it)] if script.kind == ScriptKind::Expression => {
                        native::compile::expression(&it.expression, &position, intern)
                    }
                    body => {
                        let completes = role == Role::Binding && has_completion(body);
                        native::compile::block(body, completes, &position, intern)
                    }
                }
            }
        };
        #[cfg(feature = "profile-qml")]
        if let Err(reason) = compiled {
            analysis.rejection = reason;
        }
        if let Ok((native, places)) = compiled {
            let source = |at: u32| offset_before(&types.erased, at);
            (analysis.native, analysis.places) =
                (Some(native), places.iter().map(|&(op, at)| (op, source(at))).collect());
        }
        analysis.edits = match types.erased.is_empty() {
            true if role != Role::File => rewrite(text, program, script.kind, role, false).map_err(in_source)?,
            _ => types.edits,
        };
        if !breaks.is_empty() {
            analysis.edits.extend(breaks);
            analysis.edits.sort_by_key(|e| e.start);
        }
        for edit in &mut analysis.edits {
            edit.start += script.start;
            edit.end += script.start;
        }
        Ok(analysis)
    }

    fn names(&self, scoping: &Scoping, method: Option<&FunctionRef>, analysis: &mut Analysis) {
        let mut free: Vec<(usize, String, bool)> = Vec::new();
        for (name, references) in scoping.root_unresolved_references() {
            if name.as_str() == "arguments" {
                analysis.uses_arguments = true;
                continue;
            }
            let written = references.iter().any(|&r| scoping.get_reference(r).is_write());
            let first = references.iter().map(|r| r.index()).min().unwrap_or(0);
            free.push((first, name.to_string(), written));
        }
        // A method's own name is looked up like any other, since a derived type can override it.
        if let Some(FunctionRef::Function(f)) = method
            && let Some(id) = &f.id
            && let Some(symbol) = id.symbol_id.get()
        {
            let references = scoping.get_resolved_reference_ids(symbol);
            if let Some(first) = references.iter().map(|r| r.index()).min() {
                let written = references.iter().any(|&r| scoping.get_reference(r).is_write());
                free.push((first, id.name.to_string(), written));
            }
        }
        free.sort_unstable();
        analysis.free = free.into_iter().map(|(_, name, written)| (name, written)).collect();
    }
}

/// The programs of a file's functions. Only of those whose name always means them, for all the file does.
fn declared(program: &Program, scoping: &Scoping, start: u32, intern: &mut dyn FnMut(&str) -> Name) -> Vec<Declared> {
    let known = |name: &str| scoping.get_root_binding(name.into()).is_some();
    let global = |name: &str| scoping.root_unresolved_references().keys().any(|n| n.as_str() == name);
    // Code made from a string can do anything to them. A declaration takes a global's name everywhere in the file.
    if global("eval") || ["Math", "Qt", "Date", "String", "undefined"].into_iter().any(known) {
        return Vec::new();
    }
    let mut functions = Vec::new();
    for statement in &program.body {
        let Statement::FunctionDeclaration(f) = statement else { continue };
        let Some((id, symbol)) = f.id.as_ref().and_then(|id| Some((id, id.symbol_id.get()?))) else { continue };
        if f.generator
            || f.r#async
            || scoping.symbol_is_mutated(symbol)
            || !scoping.symbol_redeclarations(symbol).is_empty()
        {
            continue;
        }
        let free = std::cell::RefCell::new(Vec::<String>::new());
        let position = |name: &str| {
            let mut free = free.borrow_mut();
            if let Some(i) = free.iter().position(|n| n == name) {
                return Some(i as u32);
            }
            if name == "arguments" || !(known(name) || global(name)) {
                return None;
            }
            free.push(name.to_owned());
            Some(free.len() as u32 - 1)
        };
        let compiled = native::compile::function(&f.params, f.body.as_deref(), None, &position, intern);
        let Ok((native, places)) = compiled else { continue };
        if native.ops.iter().any(|op| matches!(op, crate::unit::Op::SetFree(_))) {
            continue;
        }
        let params = f.params.items.iter().map(|p| match &p.pattern {
            BindingPattern::BindingIdentifier(id) => id.name.to_string(),
            _ => String::new(),
        });
        functions.push(Declared {
            name: id.name.to_string(),
            params: params.collect(),
            start: start + f.span.start,
            places: places.into_iter().map(|(op, at)| (op, start + at)).collect(),
            free: free.into_inner(),
            native,
        });
    }
    functions
}

fn describe(function: &FunctionRef, types: &Types, analysis: &mut Analysis) {
    let params = match function {
        FunctionRef::Function(f) => {
            analysis.name = f.id.as_ref().map(|id| id.name.to_string()).unwrap_or_default();
            analysis.is_generator = f.generator;
            analysis.gives_nothing = !f.generator && !f.r#async && f.body.as_deref().is_some_and(gives_nothing);
            &f.params
        }
        FunctionRef::Arrow(f) => &f.params,
    };
    let name = |pattern: &BindingPattern| match pattern {
        BindingPattern::BindingIdentifier(id) => id.name.to_string(),
        BindingPattern::AssignmentPattern(it) => match &it.left {
            BindingPattern::BindingIdentifier(id) => id.name.to_string(),
            _ => String::new(),
        },
        _ => String::new(),
    };
    let names = params.items.iter().map(|p| name(&p.pattern)).chain(params.rest.iter().map(|r| name(&r.rest.argument)));
    analysis.params = names.enumerate().map(|(i, name)| (name, types.params.get(i).cloned().flatten())).collect();
    analysis.returns = types.returns.clone();
}

fn expression_of<'p, 'a>(program: &'p Program<'a>) -> Option<&'p Expression<'a>> {
    match &program.body[..] {
        [Statement::ExpressionStatement(it)] => Some(&it.expression),
        _ => None,
    }
}

fn literal(expression: &Expression) -> Option<Literal> {
    Some(match expression {
        Expression::BooleanLiteral(it) => Literal::Bool(it.value),
        Expression::NullLiteral(_) => Literal::Null,
        Expression::Identifier(it) if it.name == "undefined" => Literal::Undefined,
        Expression::StringLiteral(it) => Literal::String(it.value.as_str()?.to_owned()),
        Expression::TemplateLiteral(it) if it.expressions.is_empty() => {
            Literal::String(it.quasis.first()?.value.cooked.as_ref()?.as_str()?.to_owned())
        }
        Expression::CallExpression(it) => translation(it)?,
        _ => Literal::Number(number(expression)?),
    })
}

fn number(expression: &Expression) -> Option<f64> {
    match expression {
        Expression::NumericLiteral(it) => Some(it.value),
        Expression::UnaryExpression(it) => match it.operator {
            UnaryOperator::UnaryNegation => number(&it.argument).map(|n| -n),
            UnaryOperator::UnaryPlus => number(&it.argument),
            _ => None,
        },
        _ => None,
    }
}

/// Calls of the translation functions Qt evaluates without a script: all arguments are literals.
fn translation(call: &CallExpression) -> Option<Literal> {
    let Expression::Identifier(callee) = &call.callee else { return None };
    if call.optional {
        return None;
    }
    let args = &call.arguments;
    let string = |i: usize| match args.get(i)? {
        Argument::StringLiteral(it) => it.value.as_str().map(str::to_owned),
        _ => None,
    };
    // An optional argument: absent, or a literal.
    let comment = |i: usize| if args.len() > i { string(i) } else { Some(String::new()) };
    let plural = |i: usize| match args.get(i) {
        None => Some(-1),
        Some(arg) => number(arg.as_expression()?).filter(|n| n.fract() == 0.0).map(|n| n as i32),
    };
    let few = |max: usize| (args.len() <= max).then_some(());
    Some(match callee.name.as_str() {
        "qsTr" => {
            few(3)?;
            Literal::Translation {
                context: None,
                text: string(0)?,
                comment: comment(1)?,
                plural: plural(2)?,
                id: false,
            }
        }
        "qsTranslate" => {
            few(4)?;
            Literal::Translation {
                context: Some(string(0)?),
                text: string(1)?,
                comment: comment(2)?,
                plural: plural(3)?,
                id: false,
            }
        }
        "qsTrId" => {
            few(2)?;
            Literal::Translation {
                context: None,
                text: string(0)?,
                comment: String::new(),
                plural: plural(1)?,
                id: true,
            }
        }
        "QT_TR_NOOP" | "QT_TRID_NOOP" if args.len() <= 2 => Literal::String(string(0)?),
        "QT_TRANSLATE_NOOP" if args.len() <= 3 => {
            string(0)?;
            Literal::String(string(1)?)
        }
        _ => return None,
    })
}
