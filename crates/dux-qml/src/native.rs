//! [`Native`] programs: which expressions become one, and what running one means.
//!
//! # Semantics
//!
//! A program runs on a stack of values, which starts with a function's parameters, undefined for missing ones. It
//! starts at op 0 and ends at `Return`, which gives the value on top, or with what was thrown. It gives exactly what the
//! function's bytecode would. Until its first effect, a call or an assignment, a host may give up on an op and run the
//! bytecode instead: up to there nothing can be seen from outside but reads. From then on it has to carry out every op
//! as JavaScript would. [`run`] gives up on more ops than an engine may, such as those that need a JavaScript heap or
//! assign.
//!
//! A *primitive* is undefined, null, a boolean, a number or a string. *ToNumber* of undefined is NaN, of null 0, of a
//! boolean 0 or 1; of a string it gives up.
//!
//! - `Load` gives the value of a free name, and gives up where JavaScript would throw for an undeclared one.
//! - `Get` of an object gives its property, undefined when it has none. `length` of a string counts UTF-16 units. It
//!   gives up for other values, for which JavaScript throws or looks at a prototype.
//! - `GetOptional` pops undefined or null, pushes undefined and jumps. For the rest it is `Get`.
//! - `Add` with a string on either side joins both as strings, for primitives; otherwise it adds *ToNumber* of
//!   primitives. A number turns into a string by [`number_to_string`].
//! - `Sub`, `Mul`, `Div`, `Rem`, `Neg`, `Plus` take *ToNumber* of primitives. `Rem` has the sign of the dividend.
//! - `Not` and the jumps test truth: undefined, null, false, 0, NaN and `""` are false, objects true.
//! - `Lt`, `Le`, `Gt`, `Ge` compare two strings by UTF-16 units, or *ToNumber* of primitives of which none is a string.
//!   With a NaN all four are false.
//! - `StrictEq` compares primitives of one type by value, numbers as IEEE does, and objects by identity. Values of
//!   different types differ.
//! - `Eq` is `StrictEq` for values of one type. Undefined and null equal each other and nothing else. Booleans and
//!   numbers compare as numbers. It gives up for a string with a number or boolean, and an object with a string,
//!   number or boolean.
//! - `Math` takes *ToNumber* of primitives and computes what the function of the same name in this module or in
//!   [`f64`] does; see [`math`].
//! - `Text` gives the string of a primitive.
//! - `Bit` takes *ToNumber* of primitives and computes [`bit`].
//! - `Index` is `Get` with a string for a key, or with a whole number from 0 to 2^32 for its digits. It gives up for
//!   other keys, and for a string's units.
//! - `Call` and `CallFree` call a function with the arguments and push its result. They may refuse, which gives up, as
//!   long as the call didn't happen. `CallHeld` and `CallFreeHeld` call what `Callee` and `CalleeFree` found before the
//!   arguments ran, for arguments that could change it, or whose effects must not happen when there is no function.
//! - `Array` and `Object` produce new identities. Hosts without a JavaScript heap give up.
//! - `FindField` reads a settled array of ordinary records. Any possible callback requires bytecode.
//! - `Set` and `SetFree` give the original value, before the property's type converts it. So does `SetIndex`.
//! - `Try` notes where an error goes until `EndTry`, or until the program ends. The error is on top of the stack there,
//!   which is as high as it was at `Try`.
//! - `As` gives null for undefined and null, and gives up for other primitives. The type is what `Load` or `Get` gave.
//!
//! An engine value that is none of these, such as a colour or a date, makes an op give up, except in the tests for
//! truth and `Load`, `Get`, `GetOptional`, `Index` and calls, which are the same for it as for an object.
//!
//! [`run`] is the reference for the rest. The property tests compare it to PsychoScript, and an engine can test its
//! version against it.

use std::cmp::Ordering;
use std::sync::Arc;

pub use psychoscript::js_pow as pow;
use psychoscript::to_int32;

use crate::unit::{BitFn, MathFn, Native, Op};

/// A value of the reference interpreter. `O` is what an object is.
#[derive(Clone, Debug, PartialEq)]
pub enum Value<O> {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(Arc<str>),
    Object(O),
}

/// What a program reads from outside. `None` makes it give up.
pub trait Host {
    /// Its equality is identity.
    type Object: Clone + PartialEq;
    /// What a function throws.
    type Error;
    fn load(&self, free: u32) -> Option<Value<Self::Object>>;
    fn get(&self, object: &Self::Object, name: &str) -> Option<Value<Self::Object>>;
    /// Whether `object` is of the type `ty`.
    fn is(&self, object: &Self::Object, ty: &Self::Object) -> Option<bool>;
    /// Calls a method. `None` is refusing, without having called.
    fn call(&self, object: &Value<Self::Object>, name: &str, args: &[Value<Self::Object>]) -> Called<Self>;
    /// Calls the value of a free name.
    fn call_free(&self, free: u32, args: &[Value<Self::Object>]) -> Called<Self>;
}

/// What a call, or a whole program, gives: nothing when it gave up, or what was thrown.
pub type Called<H> = Option<Result<Value<<H as Host>::Object>, <H as Host>::Error>>;

/// Runs a program without parameters. `None` is giving up.
pub fn run<H: Host>(program: &Native, host: &H) -> Called<H> {
    let mut stack: Vec<Value<H::Object>> = Vec::new();
    let mut at = 0;
    // [`Host::Error`] can't become a value, so only a `catch` that drops it at once runs.
    let mut catches: Vec<(usize, usize)> = Vec::new();
    macro_rules! called {
        ($result:expr) => {
            match $result {
                Ok(value) => stack.push(value),
                Err(error) => {
                    let Some((height, to)) = catches.pop() else { return Some(Err(error)) };
                    if !matches!(program.ops.get(to), Some(Op::Pop)) {
                        return None;
                    }
                    stack.truncate(height);
                    stack.push(Value::Undefined);
                    at = to;
                }
            }
        };
    }
    loop {
        let op = *program.ops.get(at)?;
        at += 1;
        match op {
            Op::Number(n) => stack.push(Value::Number(n)),
            Op::Bool(b) => stack.push(Value::Bool(b)),
            Op::String(s) => stack.push(Value::String(program.strings.get(s as usize)?.clone())),
            Op::Null => stack.push(Value::Null),
            Op::Undefined => stack.push(Value::Undefined),
            Op::Load(free) => stack.push(host.load(free)?),
            Op::Get(name) => {
                let object = stack.pop()?;
                stack.push(get(program, host, object, name)?);
            }
            Op::GetOptional(name, end) => match stack.pop()? {
                Value::Undefined | Value::Null => {
                    stack.push(Value::Undefined);
                    at = end as usize;
                }
                object => stack.push(get(program, host, object, name)?),
            },
            Op::Neg => {
                let n = to_number(&stack.pop()?)?;
                stack.push(Value::Number(-n));
            }
            Op::Plus => {
                let n = to_number(&stack.pop()?)?;
                stack.push(Value::Number(n));
            }
            Op::Not => {
                let b = truthy(&stack.pop()?);
                stack.push(Value::Bool(!b));
            }
            Op::Jump(to) | Op::Loop(to) => at = to as usize,
            Op::Leave => return None,
            Op::JumpIfFalse(to) => {
                if !truthy(&stack.pop()?) {
                    at = to as usize;
                }
            }
            Op::JumpIfFalsyKeep(to) | Op::JumpIfTruthyKeep(to) | Op::JumpIfNotNullishKeep(to) => {
                let value = stack.last()?;
                let jump = match op {
                    Op::JumpIfFalsyKeep(_) => !truthy(value),
                    Op::JumpIfTruthyKeep(_) => truthy(value),
                    _ => !matches!(value, Value::Undefined | Value::Null),
                };
                if jump {
                    at = to as usize;
                } else {
                    stack.pop();
                }
            }
            Op::Math(f, count) => {
                let from = stack.len().checked_sub(count as usize)?;
                let args = stack[from..].iter().map(to_number).collect::<Option<Vec<f64>>>()?;
                stack.truncate(from);
                stack.push(Value::Number(math(f, &args)?));
            }
            Op::As => {
                let ty = stack.pop()?;
                let value = stack.pop()?;
                stack.push(match (&value, &ty) {
                    (Value::Undefined | Value::Null, _) => Value::Null,
                    (Value::Object(object), Value::Object(ty)) => match host.is(object, ty)? {
                        true => value,
                        false => Value::Null,
                    },
                    _ => return None,
                });
            }
            Op::Index => {
                let key = stack.pop()?;
                let object = stack.pop()?;
                stack.push(index(host, &object, &key)?);
            }
            Op::SkipNullish(end) => {
                if let Some(top @ (Value::Undefined | Value::Null)) = stack.last_mut() {
                    *top = Value::Undefined;
                    at = end as usize;
                }
            }
            // A general host cannot promise silent writes or stable reads throughout a loop.
            Op::Set(_)
            | Op::SetFree(_)
            | Op::Counted(..)
            | Op::FindField(..)
            | Op::NewDate(..)
            | Op::Array(_)
            | Op::Object(..)
            | Op::RegExp(..)
            | Op::SetIndex
            | Op::Throw
            | Op::New(_)
            | Op::CallValue(_)
            | Op::TypeOfFree(_) => {
                return None;
            }
            Op::SetLocal(slot) => *stack.get_mut(slot as usize)? = stack.last()?.clone(),
            Op::Dup => stack.push(stack.last()?.clone()),
            Op::TypeOf => {
                let name = match stack.pop()? {
                    Value::Undefined => "undefined",
                    Value::Null => "object",
                    Value::Bool(_) => "boolean",
                    Value::Number(_) => "number",
                    Value::String(_) => "string",
                    Value::Object(_) => return None,
                };
                stack.push(Value::String(name.into()));
            }
            Op::Text => {
                let mut text = String::new();
                push_string(&mut text, &stack.pop()?)?;
                stack.push(Value::String(text.into()));
            }
            Op::Try(to) => catches.push((stack.len(), to as usize)),
            Op::EndTry => drop(catches.pop()?),
            // Methods of this host never change.
            Op::Callee(_) => match stack.last()? {
                Value::Undefined | Value::Null => return None,
                _ => stack.push(Value::Undefined),
            },
            Op::CalleeFree(_) => stack.push(Value::Undefined),
            Op::Local(slot) => stack.push(stack.get(slot as usize)?.clone()),
            Op::Call(name, count) | Op::CallHeld(name, count) => {
                let args = stack.split_off(stack.len().checked_sub(count as usize)?);
                if matches!(op, Op::CallHeld(..)) {
                    stack.pop()?;
                }
                let object = stack.pop()?;
                called!(host.call(&object, program.names.get(name as usize)?, &args)?);
            }
            Op::CallFree(free, count) | Op::CallFreeHeld(free, count) => {
                let args = stack.split_off(stack.len().checked_sub(count as usize)?);
                if matches!(op, Op::CallFreeHeld(..)) {
                    stack.pop()?;
                }
                called!(host.call_free(free, &args)?);
            }
            Op::Pop => {
                stack.pop()?;
            }
            Op::Return => return stack.pop().map(Ok),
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
            | Op::Bit(_) => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                stack.push(binary(op, &a, &b)?);
            }
        }
    }
}

fn get<H: Host>(program: &Native, host: &H, object: Value<H::Object>, name: u32) -> Option<Value<H::Object>> {
    let name = program.names.get(name as usize)?;
    match object {
        Value::Object(object) => host.get(&object, name),
        Value::String(s) if &**name == "length" => Some(Value::Number(s.encode_utf16().count() as f64)),
        _ => None,
    }
}

fn index<H: Host>(host: &H, object: &Value<H::Object>, key: &Value<H::Object>) -> Option<Value<H::Object>> {
    let Value::Object(object) = object else { return None };
    match key {
        Value::String(name) => host.get(object, name),
        Value::Number(n) if n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(n) => {
            host.get(object, &number_to_string(*n))
        }
        _ => None,
    }
}

fn truthy<O>(value: &Value<O>) -> bool {
    match value {
        Value::Undefined | Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => *n != 0.0 && !n.is_nan(),
        Value::String(s) => !s.is_empty(),
        Value::Object(_) => true,
    }
}

fn to_number<O>(value: &Value<O>) -> Option<f64> {
    match value {
        Value::Undefined => Some(f64::NAN),
        Value::Null => Some(0.0),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Number(n) => Some(*n),
        Value::String(_) | Value::Object(_) => None,
    }
}

fn binary<O: PartialEq>(op: Op, a: &Value<O>, b: &Value<O>) -> Option<Value<O>> {
    let numbers = || Some((to_number(a)?, to_number(b)?));
    Some(match op {
        Op::Add => {
            if matches!((a, b), (Value::String(_), _) | (_, Value::String(_))) {
                let mut text = String::new();
                push_string(&mut text, a)?;
                push_string(&mut text, b)?;
                Value::String(text.into())
            } else {
                let (a, b) = numbers()?;
                Value::Number(a + b)
            }
        }
        Op::Sub | Op::Mul | Op::Div | Op::Rem => {
            let (a, b) = numbers()?;
            Value::Number(match op {
                Op::Sub => a - b,
                Op::Mul => a * b,
                Op::Div => a / b,
                _ => a % b,
            })
        }
        Op::Lt | Op::Le | Op::Gt | Op::Ge => {
            let order = match (a, b) {
                (Value::String(a), Value::String(b)) => Some(a.encode_utf16().cmp(b.encode_utf16())),
                _ => {
                    let (a, b) = numbers()?;
                    a.partial_cmp(&b)
                }
            };
            Value::Bool(order.is_some_and(|order| match op {
                Op::Lt => order == Ordering::Less,
                Op::Le => order != Ordering::Greater,
                Op::Gt => order == Ordering::Greater,
                _ => order != Ordering::Less,
            }))
        }
        Op::Bit(f) => {
            let (a, b) = numbers()?;
            Value::Number(bit(f, a, b))
        }
        Op::StrictEq => Value::Bool(strict_eq(a, b)),
        Op::StrictNe => Value::Bool(!strict_eq(a, b)),
        Op::Eq => Value::Bool(loose_eq(a, b)?),
        Op::Ne => Value::Bool(!loose_eq(a, b)?),
        _ => return None,
    })
}

fn strict_eq<O: PartialEq>(a: &Value<O>, b: &Value<O>) -> bool {
    // The derived equality compares numbers as IEEE does.
    a == b
}

fn loose_eq<O: PartialEq>(a: &Value<O>, b: &Value<O>) -> Option<bool> {
    use Value::*;
    Some(match (a, b) {
        (Undefined | Null, Undefined | Null) => true,
        (Undefined | Null, _) | (_, Undefined | Null) => false,
        (Bool(_) | Number(_), Bool(_) | Number(_)) => to_number(a)? == to_number(b)?,
        (String(_), String(_)) | (Object(_), Object(_)) => a == b,
        _ => return None,
    })
}

fn push_string<O>(text: &mut String, value: &Value<O>) -> Option<()> {
    match value {
        Value::Undefined => text.push_str("undefined"),
        Value::Null => text.push_str("null"),
        Value::Bool(b) => text.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => text.push_str(&number_to_string(*n)),
        Value::String(s) => text.push_str(s),
        Value::Object(_) => return None,
    }
    Some(())
}

/// `String(n)`: the shortest digits that read back as `n`, with an exponent from 1e21 up and below 1e-6.
pub fn number_to_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if n == 0.0 {
        return "0".into();
    }
    let (digits, exponent) = psychoscript::shortest_digits(n.abs());
    let sign = if n < 0.0 { "-" } else { "" };
    let count = digits.len() as i32;
    // Digits before the point.
    let whole = exponent + 1;
    match whole {
        1..=21 if count <= whole => format!("{sign}{digits}{}", "0".repeat((whole - count) as usize)),
        1..=21 => format!("{sign}{}.{}", &digits[..whole as usize], &digits[whole as usize..]),
        -5..=0 => format!("{sign}0.{}{digits}", "0".repeat(-whole as usize)),
        _ => {
            let (first, rest) = digits.split_at(1);
            let point = if rest.is_empty() { "" } else { "." };
            format!("{sign}{first}{point}{rest}e{exponent:+}")
        }
    }
}

/// Whether a call with this many arguments can be a [`Op::Math`].
fn accepts(f: MathFn, count: usize) -> bool {
    match f {
        MathFn::Min | MathFn::Max => count <= u8::MAX as usize,
        MathFn::Pow | MathFn::Atan2 | MathFn::Hypot => count == 2,
        _ => count == 1,
    }
}

/// What a function of `Math` gives. `None` for a wrong number of arguments, which no program has.
pub fn math(f: MathFn, args: &[f64]) -> Option<f64> {
    if !accepts(f, args.len()) {
        return None;
    }
    let x = args.first().copied().unwrap_or(0.0);
    Some(match f {
        MathFn::Abs => x.abs(),
        MathFn::Ceil => x.ceil(),
        MathFn::Floor => x.floor(),
        MathFn::Round => round(x),
        MathFn::Trunc => x.trunc(),
        MathFn::Sign => {
            if x == 0.0 || x.is_nan() {
                x
            } else {
                x.signum()
            }
        }
        MathFn::Sqrt => x.sqrt(),
        MathFn::Pow => pow(x, args[1]),
        MathFn::Min => args.iter().copied().fold(f64::INFINITY, min),
        MathFn::Max => args.iter().copied().fold(f64::NEG_INFINITY, |a, b| -min(-a, -b)),
        MathFn::Sin => x.sin(),
        MathFn::Cos => x.cos(),
        MathFn::Tan => x.tan(),
        MathFn::Atan => x.atan(),
        MathFn::Atan2 => x.atan2(args[1]),
        MathFn::Exp => x.exp(),
        MathFn::Log => x.ln(),
        MathFn::Hypot => psychoscript::running_hypot(args),
    })
}

/// What an operator on 32 bit integers gives for two numbers.
pub fn bit(f: BitFn, a: f64, b: f64) -> f64 {
    let (a, b) = (to_int32(a), to_int32(b));
    f64::from(match f {
        BitFn::And => a & b,
        BitFn::Or => a | b,
        BitFn::Xor => a ^ b,
        BitFn::Shl => a.wrapping_shl(b as u32),
        BitFn::Shr => a.wrapping_shr(b as u32),
        BitFn::UShr => return f64::from((a as u32).wrapping_shr(b as u32)),
    })
}

/// `Math.round`: halves go up, and what rounds to zero keeps its sign.
pub fn round(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let floor = x.floor();
    let rounded = if x - floor >= 0.5 { floor + 1.0 } else { floor };
    rounded.copysign(x)
}

/// `Math.min` of two: NaN when either is, and -0 is less than 0.
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else if a < b {
        a
    } else {
        b
    }
}

pub(crate) mod compile {
    //! From an expression, or a block that only decides, names values and returns, to a program.

    use oxc_ast::ast::*;
    use oxc_ast_visit::{Visit, walk};
    use oxc_span::GetSpan;

    use crate::unit::{AS, BitFn, MathFn, Name, Native, Op};

    /// Deeper expressions are left to the bytecode.
    const MAX_DEPTH: u32 = 100;

    /// A program, and where in the script each run of its ops comes from.
    pub(crate) type Compiled = (Native, Vec<(u32, u32)>);

    struct Local {
        /// The value a `switch` tests has none.
        name: Option<String>,
        constant: bool,
        /// Where it was given a text, if it was declared with one.
        text: Option<u32>,
    }

    /// What `break` leaves.
    struct Exit {
        start: u32,
        /// How many locals there are outside.
        locals: usize,
        tries: usize,
        breaks: Vec<usize>,
        /// The jumps of `continue`, of a loop.
        continues: Option<Vec<usize>>,
    }

    pub(crate) struct Compiler<'c> {
        /// The free names of the function, by position.
        free: &'c dyn Fn(&str) -> Option<u32>,
        intern: &'c mut dyn FnMut(&str) -> Name,
        program: Native,
        depth: u32,
        /// What is on the stack between statements.
        locals: Vec<Local>,
        exits: Vec<Exit>,
        /// How many `try` blocks are around.
        tries: usize,
        places: Vec<(u32, u32)>,
        reason: &'static str,
        /// No expression statement is the value of the whole.
        function: bool,
        /// Whether a text grew in the loop at hand, all of which is the bytecode's then.
        grows: bool,
    }

    pub(crate) fn expression(
        expression: &Expression,
        free: &dyn Fn(&str) -> Option<u32>,
        intern: &mut dyn FnMut(&str) -> Name,
    ) -> Result<Compiled, &'static str> {
        let mut c = Compiler::new(free, intern);
        c.result(expression).ok_or(c.reason)?;
        Ok(c.finish())
    }

    pub(crate) fn block(
        body: &[Statement],
        completes: bool,
        free: &dyn Fn(&str) -> Option<u32>,
        intern: &mut dyn FnMut(&str) -> Name,
    ) -> Result<Compiled, &'static str> {
        let mut c = Compiler::new(free, intern);
        c.function = !completes;
        let mut inner = body;
        while let [Statement::BlockStatement(it)] = inner {
            inner = &it.body;
        }
        c.hoist(inner).ok_or(c.reason)?;
        if !c.statements(inner, completes).ok_or(c.reason)? {
            c.program.ops.extend([Op::Undefined, Op::Return]);
        }
        Ok(c.finish())
    }

    pub(crate) fn function(
        params: &FormalParameters,
        body: Option<&FunctionBody>,
        expression: Option<&Expression>,
        free: &dyn Fn(&str) -> Option<u32>,
        intern: &mut dyn FnMut(&str) -> Name,
    ) -> Result<Compiled, &'static str> {
        if params.rest.is_some() || body.is_some_and(|b| !b.directives.is_empty()) {
            return Err("rest or directive");
        }
        let mut c = Compiler::new(free, intern);
        // On the stack from the start. A default can name only the parameters before its own.
        for _ in &params.items {
            c.locals.push(Local { name: None, constant: false, text: None });
        }
        for (i, param) in params.items.iter().enumerate() {
            let BindingPattern::BindingIdentifier(id) = &param.pattern else {
                return Err("destructured parameter");
            };
            let name = id.name.as_str();
            if c.local(name).is_some() || is_reserved(name) {
                return Err("shadowed parameter");
            }
            if let Some(default) = &param.initializer {
                c.op(Op::Local(i as u32));
                c.op(Op::Undefined);
                c.op(Op::StrictEq);
                let given = c.op(Op::JumpIfFalse(0));
                c.expression(default).ok_or(c.reason)?;
                c.op(Op::SetLocal(i as u32));
                c.op(Op::Pop);
                c.program.ops[given] = Op::JumpIfFalse(c.here());
            }
            c.locals[i].name = Some(name.to_owned());
        }
        // A method falls through to undefined. Only a concise arrow returns its expression.
        c.function = true;
        if let Some(expr) = expression {
            c.result(expr).ok_or(c.reason)?;
        } else {
            let statements = &body.ok_or("missing body")?.statements;
            if let [Statement::ForStatement(it), rest @ ..] = statements.as_slice()
                && params.items.iter().all(|p| p.initializer.is_none())
                && let Some(program) = c.counted(it, rest)
            {
                return Ok((program, Vec::new()));
            }
            c.hoist(statements).ok_or(c.reason)?;
            if !c.statements(statements, false).ok_or(c.reason)? {
                c.program.ops.extend([Op::Undefined, Op::Return]);
            }
        }
        Ok(c.finish())
    }

    fn is_reserved(name: &str) -> bool {
        matches!(name, "undefined" | "Math" | "Qt" | AS)
    }

    /// Whether it is a text whatever its parts are.
    fn is_text(value: &Expression) -> bool {
        match value.without_parentheses() {
            Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => true,
            Expression::BinaryExpression(it) if it.operator == BinaryOperator::Addition => {
                is_text(&it.left) || is_text(&it.right)
            }
            _ => false,
        }
    }

    /// Whether a run that did this can't start over.
    fn has_effect(op: &Op) -> bool {
        matches!(
            op,
            Op::Call(..)
                | Op::CallHeld(..)
                | Op::CallFree(..)
                | Op::CallFreeHeld(..)
                | Op::CallValue(_)
                | Op::New(_)
                | Op::Set(_)
                | Op::SetFree(_)
                | Op::SetIndex
        )
    }

    /// Whether computing these can change what a name means, or be seen when it should not happen.
    fn has_effects(arguments: &[Argument]) -> bool {
        struct Effects(bool);
        impl<'a> Visit<'a> for Effects {
            fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
                let object = match &it.callee {
                    Expression::StaticMemberExpression(m) => m.object.get_identifier_reference(),
                    _ => None,
                };
                self.0 |= !object.is_some_and(|o| matches!(o.name.as_str(), "Math" | "Qt"));
                walk::walk_call_expression(self, it);
            }
            fn visit_new_expression(&mut self, _: &NewExpression<'a>) {
                self.0 = true;
            }
            fn visit_assignment_expression(&mut self, _: &AssignmentExpression<'a>) {
                self.0 = true;
            }
            fn visit_update_expression(&mut self, _: &UpdateExpression<'a>) {
                self.0 = true;
            }
        }
        let mut effects = Effects(false);
        arguments.iter().for_each(|a| effects.visit_argument(a));
        effects.0
    }

    fn math_fn(name: &str) -> Option<MathFn> {
        Some(match name {
            "abs" => MathFn::Abs,
            "ceil" => MathFn::Ceil,
            "floor" => MathFn::Floor,
            "round" => MathFn::Round,
            "trunc" => MathFn::Trunc,
            "sign" => MathFn::Sign,
            "sqrt" => MathFn::Sqrt,
            "pow" => MathFn::Pow,
            "min" => MathFn::Min,
            "max" => MathFn::Max,
            "sin" => MathFn::Sin,
            "cos" => MathFn::Cos,
            "tan" => MathFn::Tan,
            "atan" => MathFn::Atan,
            "atan2" => MathFn::Atan2,
            "exp" => MathFn::Exp,
            "log" => MathFn::Log,
            "hypot" => MathFn::Hypot,
            _ => return None,
        })
    }

    fn math_constant(name: &str) -> Option<f64> {
        use std::f64::consts::*;
        Some(match name {
            "PI" => PI,
            "E" => E,
            "LN2" => LN_2,
            "LN10" => LN_10,
            "LOG2E" => LOG2_E,
            "LOG10E" => LOG10_E,
            "SQRT2" => SQRT_2,
            "SQRT1_2" => FRAC_1_SQRT_2,
            _ => return None,
        })
    }

    fn binary(operator: BinaryOperator) -> Option<Op> {
        Some(match operator {
            BinaryOperator::Addition => Op::Add,
            BinaryOperator::Subtraction => Op::Sub,
            BinaryOperator::Multiplication => Op::Mul,
            BinaryOperator::Division => Op::Div,
            BinaryOperator::Remainder => Op::Rem,
            BinaryOperator::Exponential => Op::Math(MathFn::Pow, 2),
            BinaryOperator::LessThan => Op::Lt,
            BinaryOperator::LessEqualThan => Op::Le,
            BinaryOperator::GreaterThan => Op::Gt,
            BinaryOperator::GreaterEqualThan => Op::Ge,
            BinaryOperator::Equality => Op::Eq,
            BinaryOperator::Inequality => Op::Ne,
            BinaryOperator::StrictEquality => Op::StrictEq,
            BinaryOperator::StrictInequality => Op::StrictNe,
            BinaryOperator::BitwiseAnd => Op::Bit(BitFn::And),
            BinaryOperator::BitwiseOR => Op::Bit(BitFn::Or),
            BinaryOperator::BitwiseXOR => Op::Bit(BitFn::Xor),
            BinaryOperator::ShiftLeft => Op::Bit(BitFn::Shl),
            BinaryOperator::ShiftRight => Op::Bit(BitFn::Shr),
            BinaryOperator::ShiftRightZeroFill => Op::Bit(BitFn::UShr),
            _ => return None,
        })
    }

    /// Ops with the same result whenever they run, and nothing else.
    fn constant(op: Op, program: &Native) -> Option<super::Value<()>> {
        Some(match op {
            Op::Number(n) => super::Value::Number(n),
            Op::Bool(b) => super::Value::Bool(b),
            Op::String(s) => super::Value::String(program.strings[s as usize].clone()),
            Op::Null => super::Value::Null,
            Op::Undefined => super::Value::Undefined,
            _ => return None,
        })
    }

    pub(crate) fn position<T: PartialEq>(list: &mut Vec<T>, item: T) -> u32 {
        let at = list.iter().position(|x| *x == item).unwrap_or_else(|| {
            list.push(item);
            list.len() - 1
        });
        at as u32
    }

    impl<'c> Compiler<'c> {
        fn new(free: &'c dyn Fn(&str) -> Option<u32>, intern: &'c mut dyn FnMut(&str) -> Name) -> Self {
            Self {
                free,
                intern,
                program: Native::default(),
                depth: 0,
                locals: Vec::new(),
                exits: Vec::new(),
                tries: 0,
                places: Vec::new(),
                reason: "unsupported operand",
                function: false,
                grows: false,
            }
        }

        // A counted numeric loop has its own entry point. All reads and writes, including those of
        // the return expression, are checked together before the host commits to the first iteration.
        fn counted(&mut self, it: &ForStatement, rest: &[Statement]) -> Option<Native> {
            let count = self.locals.len();
            let program = self.counted_inner(it, rest);
            self.locals.truncate(count);
            self.exits.clear();
            (self.depth, self.tries) = (0, 0);
            self.places.clear();
            let made = std::mem::take(&mut self.program);
            program.map(|()| made)
        }

        fn counted_inner(&mut self, it: &ForStatement, rest: &[Statement]) -> Option<()> {
            let ForStatementInit::VariableDeclaration(init) = it.init.as_ref()? else { return None };
            let [decl] = init.declarations.as_slice() else { return None };
            let BindingPattern::BindingIdentifier(id) = &decl.id else { return None };
            let Expression::BinaryExpression(test) = it.test.as_ref()? else { return None };
            let Expression::Identifier(counter) = &test.left else { return None };
            let Expression::Identifier(bound) = &test.right else { return None };
            let Expression::UpdateExpression(update) = it.update.as_ref()? else { return None };
            let SimpleAssignmentTarget::AssignmentTargetIdentifier(step) = &update.argument else { return None };
            if init.kind != VariableDeclarationKind::Let
                || !matches!(&decl.init,Some(Expression::NumericLiteral(n)) if n.value == 0.)
                || test.operator != BinaryOperator::LessThan
                || update.operator != UpdateOperator::Increment
                || id.name != counter.name
                || id.name != step.name
                || self.local(&id.name).is_some()
                || (self.free)(&id.name).is_some()
                || is_reserved(&id.name)
            {
                return None;
            }
            let bound = self.local(&bound.name)?;
            self.op(Op::Counted(bound, 0));
            self.locals.push(Local { name: Some(id.name.to_string()), constant: true, text: None });
            self.statement(&it.body, false)?;
            self.locals.pop();
            let end = self.here();
            self.program.ops[0] = Op::Counted(bound, end);
            match rest {
                [] => {
                    self.op(Op::Undefined);
                }
                [Statement::ReturnStatement(ret)] => self.expression(ret.argument.as_ref()?)?,
                _ => return None,
            }
            if self.program.ops[1..].iter().any(|op| {
                !matches!(
                    op,
                    Op::Number(_)
                        | Op::Local(_)
                        | Op::Load(_)
                        | Op::Get(_)
                        | Op::Set(_)
                        | Op::SetFree(_)
                        | Op::Add
                        | Op::Sub
                        | Op::Mul
                        | Op::Div
                        | Op::Rem
                        | Op::Neg
                        | Op::Pop
                        | Op::Undefined
                )
            }) {
                return None;
            }
            self.op(Op::Return);
            Some(())
        }

        /// The ops from here on come from this place, as far as errors and stacks show.
        fn at(&mut self, start: u32) {
            let op = self.here();
            match self.places.last_mut() {
                Some((_, at)) if *at == start => {}
                Some((last, at)) if *last == op => *at = start,
                _ => self.places.push((op, start)),
            }
        }

        /// A call or a member comes from its start, but what it is of may be in parentheses. Errors of the latter, like
        /// that there is no such function, come from there. That place is the first of the two then.
        fn at_member(&mut self, start: u32, object: &Expression) {
            let (object, op) = (object.without_parentheses().span().start, self.here());
            self.at(start);
            if object != start {
                self.places.extend([(op, object), (op, start)]);
            }
        }

        fn op(&mut self, op: Op) -> usize {
            self.program.ops.push(op);
            self.program.ops.len() - 1
        }

        fn here(&self) -> u32 {
            self.program.ops.len() as u32
        }

        fn finish(mut self) -> Compiled {
            // Folding leaves strings behind.
            let strings = std::mem::take(&mut self.program.strings);
            for op in &mut self.program.ops {
                let mut keep = |s: &mut u32| *s = position(&mut self.program.strings, strings[*s as usize].clone());
                match op {
                    Op::String(s) => keep(s),
                    Op::RegExp(source, flags) => {
                        keep(source);
                        keep(flags);
                    }
                    _ => {}
                }
            }
            (self.program, self.places)
        }

        /// Adds an op for the values pushed from `from` on, or its result when they are constants.
        fn fold(&mut self, from: usize, op: Op, count: usize) {
            let ops = &self.program.ops[from..];
            let constants = ops.iter().all(|op| constant(*op, &self.program).is_some());
            if ops.len() == count && constants {
                struct Nothing;
                impl super::Host for Nothing {
                    type Object = ();
                    type Error = ();
                    fn load(&self, _: u32) -> Option<super::Value<()>> {
                        None
                    }
                    fn get(&self, (): &(), _: &str) -> Option<super::Value<()>> {
                        None
                    }
                    fn is(&self, (): &(), (): &()) -> Option<bool> {
                        None
                    }
                    fn call(&self, _: &super::Value<()>, _: &str, _: &[super::Value<()>]) -> super::Called<Self> {
                        None
                    }
                    fn call_free(&self, _: u32, _: &[super::Value<()>]) -> super::Called<Self> {
                        None
                    }
                }
                let ops = ops.iter().copied().chain([op, Op::Return]).collect();
                let program = Native { ops, names: Vec::new(), strings: self.program.strings.clone() };
                if let Some(Ok(value)) = super::run(&program, &Nothing) {
                    self.program.ops.truncate(from);
                    self.places.truncate(self.places.partition_point(|(op, _)| (*op as usize) < from));
                    match value {
                        super::Value::Number(n) => drop(self.op(Op::Number(n))),
                        super::Value::Bool(b) => drop(self.op(Op::Bool(b))),
                        super::Value::String(s) => self.string(&s),
                        super::Value::Null => drop(self.op(Op::Null)),
                        _ => drop(self.op(Op::Undefined)),
                    }
                    return;
                }
            }
            self.op(op);
        }

        fn string(&mut self, text: &str) {
            let at = self.text(text);
            self.op(Op::String(at));
        }

        fn text(&mut self, text: &str) -> u32 {
            let text = (self.intern)(text);
            position(&mut self.program.strings, text)
        }

        fn name(&mut self, name: &str) -> u32 {
            let name = (self.intern)(name);
            position(&mut self.program.names, name)
        }

        /// Returns whether no path gets to their end. `last` is whether the function ends after them, which makes an
        /// expression at their end its value.
        fn statements(&mut self, body: &[Statement], last: bool) -> Option<bool> {
            // Empty statements leave the value alone.
            let count = body.iter().rposition(|s| !matches!(s, Statement::EmptyStatement(_))).map_or(0, |i| i + 1);
            let body = &body[..count];
            for (i, statement) in body.iter().enumerate() {
                if self.statement(statement, last && i + 1 == count)? {
                    // What follows never runs, but may declare something.
                    let rest = body[i + 1..].iter().all(|s| !matches!(s, Statement::FunctionDeclaration(_)));
                    self.reason = "function after the end";
                    return rest.then_some(true);
                }
            }
            Some(false)
        }

        /// Statements with a scope of their own.
        fn scope(&mut self, body: &[Statement], last: bool) -> Option<bool> {
            let count = self.locals.len();
            let returns = self.statements(body, last)?;
            if !returns {
                self.pop_locals(count);
            }
            self.locals.truncate(count);
            Some(returns)
        }

        fn pop_locals(&mut self, down_to: usize) {
            for _ in down_to..self.locals.len() {
                self.op(Op::Pop);
            }
        }

        /// Every `var` in here is there from the start.
        fn hoist(&mut self, body: &[Statement]) -> Option<()> {
            struct Vars(Vec<String>, bool);
            impl<'a> Visit<'a> for Vars {
                fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
                    if it.kind == VariableDeclarationKind::Var {
                        for d in &it.declarations {
                            match &d.id {
                                BindingPattern::BindingIdentifier(id) => self.0.push(id.name.to_string()),
                                _ => self.1 = true,
                            }
                        }
                    }
                }
                fn visit_expression(&mut self, _: &Expression<'a>) {}
                fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
                fn visit_class(&mut self, _: &Class<'a>) {}
            }
            let mut vars = Vars(Vec::new(), false);
            body.iter().for_each(|s| vars.visit_statement(s));
            if vars.1 {
                self.reason = "pattern";
                return None;
            }
            for name in vars.0 {
                // A parameter's name again is the parameter.
                if self.local(&name).is_none() {
                    self.op(Op::Undefined);
                    self.name_local(&name, false)?;
                }
            }
            Some(())
        }

        /// Names the value on top of the stack.
        fn name_local(&mut self, name: &str, constant: bool) -> Option<()> {
            // The same name with two meanings, as far as is known here.
            if (self.free)(name).is_some() || self.local(name).is_some() || is_reserved(name) {
                self.reason = "shadowed name";
                return None;
            }
            self.locals.push(Local { name: Some(name.to_owned()), constant, text: None });
            Some(())
        }

        fn declare(&mut self, it: &VariableDeclaration) -> Option<()> {
            for declarator in &it.declarations {
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    self.reason = "pattern";
                    return None;
                };
                let name = id.name.as_str();
                match &declarator.init {
                    Some(value) => self.expression(value)?,
                    None if it.kind == VariableDeclarationKind::Var => continue,
                    None => {
                        self.op(Op::Undefined);
                    }
                }
                if it.kind == VariableDeclarationKind::Var {
                    let at = self.local(name)?;
                    self.op(Op::SetLocal(at));
                    self.op(Op::Pop);
                } else {
                    self.name_local(name, it.kind != VariableDeclarationKind::Let)?;
                }
                let at = self.local(name)? as usize;
                self.locals[at].text = declarator.init.as_ref().is_some_and(is_text).then(|| self.here());
            }
            Some(())
        }

        fn local(&self, name: &str) -> Option<u32> {
            self.locals.iter().position(|l| l.name.as_deref() == Some(name)).map(|i| i as u32)
        }

        /// The place of a local that is assigned to.
        fn variable(&mut self, name: &str) -> Option<u32> {
            let at = self.local(name)?;
            if self.locals[at as usize].constant {
                self.reason = "assignment to a constant";
                return None;
            }
            Some(at)
        }

        /// To the end of the innermost loop's round, or out of what is around.
        fn jump_out(&mut self, on: bool) -> Option<()> {
            let of = self.exits.iter().rposition(|e| !on || e.continues.is_some())?;
            let Exit { locals, tries, .. } = self.exits[of];
            for _ in tries..self.tries {
                self.op(Op::EndTry);
            }
            self.pop_locals(locals);
            let jump = self.op(Op::Jump(0));
            let exit = &mut self.exits[of];
            if on { exit.continues.as_mut()? } else { &mut exit.breaks }.push(jump);
            Some(())
        }

        /// A loop that only reads and calls functions by name. Methods and assignments could each leave the VM an op in
        /// every round, which costs an entry each.
        fn repeat(
            &mut self,
            test: Option<&Expression>,
            body: &Statement,
            update: Option<&Expression>,
            first: bool,
        ) -> Option<()> {
            let start = self.here();
            let test_at = |c: &mut Self| {
                Some(match test {
                    Some(test) => {
                        c.expression(test)?;
                        Some(c.op(Op::JumpIfFalse(0)))
                    }
                    None => None,
                })
            };
            self.exits.push(Exit {
                start,
                locals: self.locals.len(),
                tries: self.tries,
                breaks: Vec::new(),
                continues: Some(Vec::new()),
            });
            let mut out = if first { None } else { test_at(self)? };
            self.statement(body, false)?;
            let continues = self.exits.last_mut()?.continues.replace(Vec::new())?;
            self.patch(continues);
            if let Some(update) = update {
                self.discarded(update)?;
            }
            if first {
                out = test_at(self)?;
            }
            let exit = self.exits.pop()?;
            self.op(Op::Loop(start));
            let end = self.here();
            if let Some(out) = out {
                self.program.ops[out] = Op::JumpIfFalse(end);
            }
            self.patch(exit.breaks);
            let ops = &self.program.ops[start as usize..];
            let leaves = ops.contains(&Op::Leave);
            if ops.iter().any(|op| has_effect(op) && (leaves || !matches!(op, Op::CallFree(..) | Op::CallFreeHeld(..))))
            {
                self.reason = "effect in a loop";
                return None;
            }
            Some(())
        }

        fn for_loop(&mut self, it: &ForStatement) -> Option<()> {
            let outside = self.locals.len();
            match &it.init {
                None => {}
                Some(ForStatementInit::VariableDeclaration(it)) => self.declare(it)?,
                Some(init) => {
                    self.expression(init.as_expression()?)?;
                    self.op(Op::Pop);
                }
            }
            self.repeat(it.test.as_ref(), &it.body, it.update.as_ref(), false)?;
            self.pop_locals(outside);
            self.locals.truncate(outside);
            Some(())
        }

        /// What isn't compiled, where not all runs come: one that does is the bytecode's from its start.
        fn statement(&mut self, statement: &Statement, last: bool) -> Option<bool> {
            let ops = self.program.ops.len();
            let state = (self.locals.len(), self.exits.len(), self.tries, self.depth);
            if let Some(returns) = self.compiled(statement, last) {
                return Some(returns);
            }
            if self.grows && self.exits[..state.1].iter().any(|e| e.continues.is_some()) {
                return None;
            }
            self.grows = false;
            let before = &self.program.ops[..ops];
            let sometimes = before.iter().any(|op| {
                matches!(
                    op,
                    Op::JumpIfFalse(_) | Op::JumpIfFalsyKeep(_) | Op::JumpIfTruthyKeep(_) | Op::JumpIfNotNullishKeep(_)
                )
            });
            if !sometimes || before.iter().any(has_effect) {
                return None;
            }
            self.program.ops.truncate(ops);
            self.places.truncate(self.places.partition_point(|(op, _)| (*op as usize) < ops));
            self.locals.truncate(state.0);
            self.exits.truncate(state.1);
            (self.tries, self.depth) = (state.2, state.3);
            for exit in &mut self.exits {
                exit.breaks.retain(|at| *at < ops);
                if let Some(all) = &mut exit.continues {
                    all.retain(|at| *at < ops);
                }
            }
            self.op(Op::Leave);
            Some(true)
        }

        fn patch(&mut self, jumps: Vec<usize>) {
            let here = self.here();
            for at in jumps {
                self.program.ops[at] = Op::Jump(here);
            }
        }

        fn try_catch(&mut self, it: &TryStatement) -> Option<bool> {
            let handler = it.handler.as_ref().filter(|_| it.finalizer.is_none())?;
            let start = self.op(Op::Try(0));
            self.tries += 1;
            let mut returns = self.scope(&it.block.body, false)?;
            self.tries -= 1;
            let end = (!returns).then(|| {
                self.op(Op::EndTry);
                self.op(Op::Jump(0))
            });
            self.program.ops[start] = Op::Try(self.here());
            let outside = self.locals.len();
            match &handler.param {
                None => {
                    self.op(Op::Pop);
                }
                Some(param) => {
                    let BindingPattern::BindingIdentifier(id) = &param.pattern else { return None };
                    self.name_local(&id.name, false)?;
                }
            }
            let caught = self.scope(&handler.body.body, false)?;
            if !caught {
                self.pop_locals(outside);
            }
            self.locals.truncate(outside);
            returns &= caught;
            if let Some(end) = end {
                self.patch(vec![end]);
            }
            Some(returns)
        }

        fn switch(&mut self, it: &SwitchStatement) -> Option<bool> {
            self.expression(&it.discriminant)?;
            let outside = self.locals.len();
            self.locals.push(Local { name: None, constant: true, text: None });
            let (start, tries) = (self.here(), self.tries);
            self.exits.push(Exit { start, locals: outside + 1, tries, breaks: Vec::new(), continues: None });
            let mut jumps = Vec::new();
            for case in &it.cases {
                let Some(test) = &case.test else { continue };
                self.op(Op::Local(outside as u32));
                self.expression(test)?;
                self.op(Op::StrictNe);
                jumps.push(self.op(Op::JumpIfFalse(0)));
            }
            let otherwise = self.op(Op::Jump(0));
            let mut jumps = jumps.into_iter();
            let (mut default, mut returns) = (None, false);
            for case in &it.cases {
                // Another case could jump over its declarations.
                if case.consequent.iter().any(|s| matches!(s, Statement::VariableDeclaration(_))) {
                    return None;
                }
                let here = self.here();
                match case.test {
                    Some(_) => self.program.ops[jumps.next()?] = Op::JumpIfFalse(here),
                    None => default = Some(here),
                }
                returns = self.statements(&case.consequent, false)?;
            }
            let end = self.here();
            let breaks = self.exits.pop()?.breaks;
            let returns = returns && breaks.is_empty() && default.is_some();
            self.program.ops[otherwise] = Op::Jump(default.unwrap_or(end));
            self.patch(breaks);
            if !returns {
                self.op(Op::Pop);
            }
            self.locals.pop();
            Some(returns)
        }

        fn compiled(&mut self, statement: &Statement, last: bool) -> Option<bool> {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return None;
            }
            let returns = match statement {
                Statement::ReturnStatement(it) => {
                    match &it.argument {
                        Some(argument) => self.result(argument)?,
                        None => {
                            self.op(Op::Undefined);
                            self.op(Op::Return);
                        }
                    }
                    true
                }
                Statement::ExpressionStatement(it) if last => {
                    self.result(&it.expression)?;
                    true
                }
                Statement::ExpressionStatement(it) if self.function => {
                    self.discarded(&it.expression)?;
                    false
                }
                Statement::BlockStatement(it) => self.scope(&it.body, last)?,
                Statement::VariableDeclaration(it) => {
                    self.declare(it)?;
                    false
                }
                Statement::SwitchStatement(it) => self.switch(it)?,
                Statement::BreakStatement(it) if it.label.is_none() => {
                    self.jump_out(false)?;
                    true
                }
                Statement::ContinueStatement(it) if it.label.is_none() => {
                    self.jump_out(true)?;
                    true
                }
                Statement::WhileStatement(it) if self.function => {
                    self.repeat(Some(&it.test), &it.body, None, false)?;
                    false
                }
                Statement::DoWhileStatement(it) if self.function => {
                    self.repeat(Some(&it.test), &it.body, None, true)?;
                    false
                }
                Statement::ForStatement(it) if self.function => {
                    self.for_loop(it)?;
                    false
                }
                Statement::TryStatement(it) if self.function && it.finalizer.is_none() => self.try_catch(it)?,
                Statement::ThrowStatement(it) => {
                    self.expression(&it.argument)?;
                    self.at(it.span.start);
                    self.op(Op::Throw);
                    true
                }
                Statement::EmptyStatement(_) => false,
                Statement::IfStatement(it) => {
                    self.expression(&it.test)?;
                    let otherwise = self.op(Op::JumpIfFalse(0));
                    let mut returns = self.statement(&it.consequent, last)?;
                    let end = (!returns && it.alternate.is_some()).then(|| self.op(Op::Jump(0)));
                    self.program.ops[otherwise] = Op::JumpIfFalse(self.here());
                    match &it.alternate {
                        Some(alternate) => returns &= self.statement(alternate, last)?,
                        None => returns = false,
                    }
                    if let Some(end) = end {
                        self.program.ops[end] = Op::Jump(self.here());
                    }
                    returns
                }
                _ => {
                    self.reason = match statement {
                        Statement::ForStatement(_) => "for",
                        Statement::ForOfStatement(_) => "for of",
                        Statement::WhileStatement(_) | Statement::DoWhileStatement(_) => "while",
                        Statement::ExpressionStatement(_) => "discarded expression",
                        Statement::TryStatement(_) => "try",
                        _ => "statement",
                    };
                    return None;
                }
            };
            self.depth -= 1;
            Some(returns)
        }

        fn expression(&mut self, expression: &Expression) -> Option<()> {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return None;
            }
            self.expression_inner(expression)?;
            self.depth -= 1;
            Some(())
        }

        /// An expression whose value nobody asks for, which makes `x++` the same as `++x`.
        fn discarded(&mut self, expression: &Expression) -> Option<()> {
            match expression {
                Expression::UpdateExpression(it) => self.update(it, false)?,
                _ => self.expression(expression)?,
            }
            self.op(Op::Pop);
            Some(())
        }

        /// An expression whose value is the program's, with only the locals below it on the stack.
        fn result(&mut self, expression: &Expression) -> Option<()> {
            match expression {
                Expression::UpdateExpression(it)
                    if !it.prefix
                        && let SimpleAssignmentTarget::StaticMemberExpression(m) = &it.argument
                        && !m.optional =>
                {
                    let object = self.locals.len() as u32;
                    self.expression(&m.object)?;
                    let name = self.name(&m.property.name);
                    self.op(Op::Dup);
                    self.at_member(m.span.start, &m.object);
                    self.op(Op::Get(name));
                    self.op(Op::Plus);
                    self.op(Op::Local(object));
                    self.op(Op::Local(object + 1));
                    self.op(Op::Number(1.0));
                    self.op(if it.operator == UpdateOperator::Increment { Op::Add } else { Op::Sub });
                    self.op(Op::Set(name));
                    self.op(Op::Pop);
                }
                _ => self.expression(expression)?,
            }
            self.op(Op::Return);
            Some(())
        }

        fn assignment(&mut self, it: &AssignmentExpression) -> Option<()> {
            let start = it.span.start;
            let op = match it.operator {
                AssignmentOperator::Assign => None,
                AssignmentOperator::LogicalAnd | AssignmentOperator::LogicalOr | AssignmentOperator::LogicalNullish => {
                    self.reason = "logical assignment";
                    return None;
                }
                operator => Some(binary(operator.to_binary_operator()?)?),
            };
            let right = |c: &mut Self| -> Option<()> {
                c.expression(&it.right)?;
                c.at(start);
                if let Some(op) = op {
                    c.op(op);
                }
                Some(())
            };
            match &it.left {
                AssignmentTarget::AssignmentTargetIdentifier(id) if self.local(&id.name).is_some() => {
                    let local = self.variable(&id.name)?;
                    // The VM lets it grow in place. Here every round would copy all of it.
                    let text = self.locals[local as usize].text.filter(|_| op == Some(Op::Add));
                    let grows = |at: u32| self.exits.iter().any(|e| e.continues.is_some() && e.start >= at);
                    if text.is_some_and(grows) {
                        self.reason = "text that grows in a loop";
                        self.grows = true;
                        return None;
                    }
                    if op.is_some() {
                        self.op(Op::Local(local));
                    }
                    right(self)?;
                    self.op(Op::SetLocal(local));
                }
                AssignmentTarget::AssignmentTargetIdentifier(id) => {
                    let free = (self.free)(&id.name)?;
                    if op.is_some() {
                        self.at(id.span.start);
                        self.op(Op::Load(free));
                    }
                    right(self)?;
                    self.op(Op::SetFree(free));
                }
                AssignmentTarget::StaticMemberExpression(m) if !m.optional => {
                    self.expression(&m.object)?;
                    let name = self.name(&m.property.name);
                    if op.is_some() {
                        self.op(Op::Dup);
                        self.at_member(m.span.start, &m.object);
                        self.op(Op::Get(name));
                    }
                    right(self)?;
                    self.op(Op::Set(name));
                }
                AssignmentTarget::ComputedMemberExpression(m) if !m.optional && op.is_none() => {
                    self.expression(&m.object)?;
                    self.expression(&m.expression)?;
                    right(self)?;
                    self.op(Op::SetIndex);
                }
                _ => {
                    self.reason = "assignment target";
                    return None;
                }
            }
            Some(())
        }

        /// `x++` and the like. What comes before the assignment stays below it when that is the value.
        fn update(&mut self, it: &UpdateExpression, used: bool) -> Option<()> {
            let start = it.span.start;
            let keep = used && !it.prefix;
            let op = if it.operator == UpdateOperator::Increment { Op::Add } else { Op::Sub };
            let step = |c: &mut Self| {
                c.op(Op::Plus);
                c.op(Op::Number(1.0));
                c.op(op);
            };
            match &it.argument {
                SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                    let target = match self.local(&id.name) {
                        Some(_) => Ok(self.variable(&id.name)?),
                        None => Err((self.free)(&id.name)?),
                    };
                    self.at(start);
                    self.op(match target {
                        Ok(local) => Op::Local(local),
                        Err(free) => Op::Load(free),
                    });
                    if keep {
                        self.op(Op::Plus);
                        self.op(Op::Dup);
                    }
                    step(self);
                    self.op(match target {
                        Ok(local) => Op::SetLocal(local),
                        Err(free) => Op::SetFree(free),
                    });
                    if keep {
                        self.op(Op::Pop);
                    }
                }
                SimpleAssignmentTarget::StaticMemberExpression(m) if !m.optional && !keep => {
                    self.expression(&m.object)?;
                    let name = self.name(&m.property.name);
                    self.op(Op::Dup);
                    self.at_member(m.span.start, &m.object);
                    self.op(Op::Get(name));
                    step(self);
                    self.op(Op::Set(name));
                }
                _ => {
                    self.reason = "update";
                    return None;
                }
            }
            Some(())
        }

        fn expression_inner(&mut self, expression: &Expression) -> Option<()> {
            match expression {
                Expression::AssignmentExpression(it) => self.assignment(it)?,
                Expression::UpdateExpression(it) => self.update(it, true)?,
                Expression::RegExpLiteral(it) => {
                    let source = self.text(it.regex.pattern.text.as_str());
                    let flags = self.text(&it.regex.flags.to_string());
                    self.op(Op::RegExp(source, flags));
                }
                Expression::BooleanLiteral(it) => {
                    self.op(Op::Bool(it.value));
                }
                Expression::NullLiteral(_) => {
                    self.op(Op::Null);
                }
                Expression::NumericLiteral(it) => {
                    self.op(Op::Number(it.value));
                }
                Expression::StringLiteral(it) => self.string(it.value.as_str()?),
                Expression::TemplateLiteral(it) => {
                    let from = self.program.ops.len();
                    self.string(it.quasis.first()?.value.cooked?.as_str()?);
                    for (value, quasi) in it.expressions.iter().zip(it.quasis.iter().skip(1)) {
                        self.expression(value)?;
                        self.at(value.span().start);
                        self.fold(from, Op::Add, 2);
                        let text = quasi.value.cooked?.as_str()?;
                        if !text.is_empty() {
                            self.string(text);
                            self.fold(from, Op::Add, 2);
                        }
                    }
                }
                Expression::Identifier(it) if it.name == "undefined" => {
                    self.op(Op::Undefined);
                }
                Expression::Identifier(it) => {
                    let op = match self.local(&it.name) {
                        Some(local) => Op::Local(local),
                        None => {
                            self.at(it.span.start);
                            Op::Load((self.free)(&it.name)?)
                        }
                    };
                    self.op(op);
                }
                Expression::ParenthesizedExpression(it) => self.expression(&it.expression)?,
                Expression::SequenceExpression(it) => {
                    for (i, expression) in it.expressions.iter().enumerate() {
                        if i > 0 {
                            self.op(Op::Pop);
                        }
                        self.expression(expression)?;
                    }
                }
                Expression::ConditionalExpression(it) => {
                    self.expression(&it.test)?;
                    let otherwise = self.op(Op::JumpIfFalse(0));
                    self.expression(&it.consequent)?;
                    let end = self.op(Op::Jump(0));
                    self.program.ops[otherwise] = Op::JumpIfFalse(self.here());
                    self.expression(&it.alternate)?;
                    self.program.ops[end] = Op::Jump(self.here());
                }
                Expression::LogicalExpression(it) => {
                    self.expression(&it.left)?;
                    let op = match it.operator {
                        LogicalOperator::And => Op::JumpIfFalsyKeep,
                        LogicalOperator::Or => Op::JumpIfTruthyKeep,
                        LogicalOperator::Coalesce => Op::JumpIfNotNullishKeep,
                    };
                    let jump = self.op(op(0));
                    self.expression(&it.right)?;
                    self.program.ops[jump] = op(self.here());
                }
                Expression::UnaryExpression(it) if it.operator == UnaryOperator::BitwiseNot => {
                    let from = self.program.ops.len();
                    self.expression(&it.argument)?;
                    self.op(Op::Number(-1.0));
                    self.fold(from, Op::Bit(BitFn::Xor), 2);
                }
                Expression::UnaryExpression(it) if it.operator == UnaryOperator::Void => {
                    self.expression(&it.argument)?;
                    self.op(Op::Pop);
                    self.op(Op::Undefined);
                }
                Expression::UnaryExpression(it) if it.operator == UnaryOperator::Typeof => {
                    if let Expression::Identifier(id) = &it.argument
                        && id.name != "undefined"
                        && self.local(&id.name).is_none()
                    {
                        let free = (self.free)(&id.name)?;
                        self.op(Op::TypeOfFree(free));
                    } else {
                        self.expression(&it.argument)?;
                        self.op(Op::TypeOf);
                    }
                }
                Expression::UnaryExpression(it) => {
                    let from = self.program.ops.len();
                    let op = match it.operator {
                        UnaryOperator::UnaryNegation => Op::Neg,
                        UnaryOperator::UnaryPlus => Op::Plus,
                        UnaryOperator::LogicalNot => Op::Not,
                        _ => return None,
                    };
                    self.expression(&it.argument)?;
                    self.at(it.span.start);
                    self.fold(from, op, 1);
                }
                Expression::BinaryExpression(it) => {
                    let op = binary(it.operator)?;
                    let from = self.program.ops.len();
                    self.expression(&it.left)?;
                    self.expression(&it.right)?;
                    self.at(it.span.start);
                    self.fold(from, op, 2);
                }
                Expression::ArrayExpression(it) => {
                    self.reason = "array spread or hole";
                    for element in &it.elements {
                        self.expression(element.as_expression()?)?;
                    }
                    self.op(Op::Array(it.elements.len() as u32));
                }
                Expression::NewExpression(it)
                    if matches!(&it.callee, Expression::Identifier(id) if id.name == "Date")
                        && self.local("Date").is_none()
                        && it.arguments.len() <= 1 =>
                {
                    let free = (self.free)("Date")?;
                    if let Some(v) = it.arguments.first() {
                        self.expression(v.as_expression()?)?;
                    }
                    self.at(it.span.start);
                    self.op(Op::NewDate(free, it.arguments.len() as u8));
                }
                Expression::NewExpression(it) => {
                    let count = u8::try_from(it.arguments.len()).ok()?;
                    self.expression(&it.callee)?;
                    self.arguments(&it.arguments)?;
                    self.at(it.span.start);
                    self.op(Op::New(count));
                }
                Expression::ObjectExpression(it) => {
                    self.reason = "object spread, method or dynamic key";
                    // Save the keys together after lowering the values. Nested literals have
                    // their own ranges and duplicate keys are defined in source order.
                    let mut names = Vec::with_capacity(it.properties.len());
                    for field in &it.properties {
                        let ObjectPropertyKind::ObjectProperty(prop) = field else { return None };
                        if prop.method || prop.computed || prop.kind != PropertyKind::Init {
                            return None;
                        }
                        let name = match &prop.key {
                            PropertyKey::StaticIdentifier(id) => id.name.as_str(),
                            PropertyKey::StringLiteral(s) => s.value.as_str()?,
                            _ => return None,
                        };
                        if name == "__proto__" {
                            return None;
                        }
                        names.push((self.intern)(name));
                        self.expression(&prop.value)?;
                    }
                    let first = self.program.names.len() as u32;
                    self.op(Op::Object(first, names.len() as u32));
                    self.program.names.extend(names);
                }
                Expression::StaticMemberExpression(it) => self.member(it, &mut Vec::new())?,
                Expression::ComputedMemberExpression(it) => self.computed(it, &mut Vec::new())?,
                Expression::CallExpression(it) => self.call(it, &mut Vec::new())?,
                Expression::ChainExpression(it) => {
                    let mut jumps = Vec::new();
                    match &it.expression {
                        ChainElement::StaticMemberExpression(it) => self.member(it, &mut jumps)?,
                        ChainElement::ComputedMemberExpression(it) => self.computed(it, &mut jumps)?,
                        ChainElement::CallExpression(it) => self.call(it, &mut jumps)?,
                        _ => return None,
                    }
                    let end = self.here();
                    for jump in jumps {
                        if let Op::GetOptional(_, to) | Op::SkipNullish(to) = &mut self.program.ops[jump] {
                            *to = end;
                        }
                    }
                }
                _ => {
                    self.reason = match expression {
                        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => "closure",
                        Expression::ThisExpression(_) => "this",
                        _ => "expression",
                    };
                    return None;
                }
            }
            Some(())
        }

        /// The object of a member, whose own `?.` skip to the end of the same chain.
        fn object(&mut self, object: &Expression, jumps: &mut Vec<usize>) -> Option<()> {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return None;
            }
            match object {
                Expression::StaticMemberExpression(it) => self.member(it, jumps)?,
                Expression::ComputedMemberExpression(it) => self.computed(it, jumps)?,
                Expression::CallExpression(it) => self.call(it, jumps)?,
                _ => self.expression(object)?,
            }
            self.depth -= 1;
            Some(())
        }

        fn member(&mut self, it: &StaticMemberExpression, jumps: &mut Vec<usize>) -> Option<()> {
            let name = &it.property.name;
            if let Expression::Identifier(object) = &it.object
                && object.name == "Math"
                && let Some(constant) = math_constant(name)
            {
                self.op(Op::Number(constant));
                return Some(());
            }
            self.object(&it.object, jumps)?;
            self.at_member(it.span.start, &it.object);
            self.get(name, it.optional, jumps);
            Some(())
        }

        fn computed(&mut self, it: &ComputedMemberExpression, jumps: &mut Vec<usize>) -> Option<()> {
            self.object(&it.object, jumps)?;
            if let Expression::StringLiteral(name) = &it.expression
                && let Some(name) = name.value.as_str().filter(|n| n.starts_with(crate::lexer::is_ident_start))
            {
                self.at_member(it.span.start, &it.object);
                self.get(name, it.optional, jumps);
                return Some(());
            }
            if it.optional {
                jumps.push(self.op(Op::SkipNullish(0)));
            }
            self.expression(&it.expression)?;
            self.at_member(it.span.start, &it.object);
            self.op(Op::Index);
            Some(())
        }

        fn get(&mut self, name: &str, optional: bool, jumps: &mut Vec<usize>) {
            let name = self.name(name);
            if optional {
                let jump = self.op(Op::GetOptional(name, 0));
                jumps.push(jump);
            } else {
                self.op(Op::Get(name));
            }
        }

        // A single captured local needs neither a closure nor a call per
        // element. Free variables in the predicate could instead be getters.
        fn find_field(&mut self, it: &CallExpression) -> Option<(u32, u32, u32)> {
            let Expression::StaticMemberExpression(method) = &it.callee else { return None };
            let Expression::Identifier(list) = &method.object else { return None };
            if method.optional || method.property.name != "find" || self.local(&list.name).is_some() {
                return None;
            }
            let [argument] = &it.arguments[..] else { return None };
            let Expression::ArrowFunctionExpression(f) = argument.as_expression()? else { return None };
            let [param] = &f.params.items[..] else { return None };
            let BindingPattern::BindingIdentifier(row) = &param.pattern else { return None };
            if f.r#async
                || f.params.rest.is_some()
                || param.initializer.is_some()
                || param.type_annotation.is_some()
                || f.return_type.is_some()
            {
                return None;
            }
            let Expression::BinaryExpression(test) = f.body.as_expression()? else { return None };
            let Expression::StaticMemberExpression(field) = &test.left else { return None };
            let Expression::Identifier(base) = &field.object else { return None };
            let Expression::Identifier(key) = &test.right else { return None };
            if test.operator != BinaryOperator::StrictEquality
                || field.optional
                || base.name != row.name
                || key.name == row.name
            {
                return None;
            }
            Some(((self.free)(&list.name)?, self.local(&key.name)?, self.name(&field.property.name)))
        }

        fn call(&mut self, it: &CallExpression, jumps: &mut Vec<usize>) -> Option<()> {
            if it.optional {
                self.reason = "optional call";
                return None;
            }
            if let Some((list, key, field)) = self.find_field(it) {
                self.op(Op::Local(key));
                self.op(Op::FindField(list, field));
                return Some(());
            }
            let from = self.program.ops.len();
            let count = u8::try_from(it.arguments.len()).ok()?;
            let start = it.span.start;
            // A property that is a date has setters, which only work on the property right there.
            let hold = |name: &str| name.starts_with("set") || has_effects(&it.arguments);
            let op = match it.callee.without_parentheses() {
                Expression::Identifier(callee)
                    if callee.name == "String" && count == 1 && self.local("String").is_none() =>
                {
                    (self.free)("String")?;
                    Op::Text
                }
                Expression::Identifier(callee) if callee.name == AS && count == 2 => Op::As,
                Expression::Identifier(callee) if self.local(&callee.name).is_some() => {
                    self.expression(&it.callee)?;
                    Op::CallValue(count)
                }
                Expression::Identifier(callee) if callee.name == "eval" => {
                    self.reason = "eval sees the variables";
                    return None;
                }
                Expression::Identifier(callee) => {
                    let free = (self.free)(&callee.name)?;
                    if hold("") {
                        self.at(start);
                        self.op(Op::CalleeFree(free));
                        Op::CallFreeHeld(free, count)
                    } else {
                        Op::CallFree(free, count)
                    }
                }
                Expression::StaticMemberExpression(callee) => {
                    let name = callee.property.name.as_str();
                    let math = matches!(&callee.object, Expression::Identifier(object) if object.name == "Math");
                    if math && let Some(f) = math_fn(name).filter(|f| super::accepts(*f, count as usize)) {
                        Op::Math(f, count)
                    } else {
                        self.object(&callee.object, jumps)?;
                        if callee.optional {
                            jumps.push(self.op(Op::SkipNullish(0)));
                        }
                        let key = self.name(name);
                        if hold(name) {
                            self.at(callee.object.without_parentheses().span().start);
                            self.op(Op::Callee(key));
                            Op::CallHeld(key, count)
                        } else {
                            Op::Call(key, count)
                        }
                    }
                }
                Expression::ComputedMemberExpression(_) => {
                    self.reason = "call of a computed member";
                    return None;
                }
                Expression::SequenceExpression(_) => {
                    self.reason = "call of the last of several";
                    return None;
                }
                callee => {
                    self.expression(callee)?;
                    Op::CallValue(count)
                }
            };
            self.arguments(&it.arguments)?;
            let object = match &it.callee {
                Expression::StaticMemberExpression(m) => &m.object,
                callee => callee,
            };
            self.at_member(start, object);
            if let Op::Math(..) = op {
                self.fold(from, op, count as usize);
            } else {
                self.op(op);
            }
            Some(())
        }

        fn arguments(&mut self, arguments: &[Argument]) -> Option<()> {
            for argument in arguments {
                if matches!(argument, Argument::SpreadElement(_)) {
                    self.reason = "spread";
                }
                self.expression(argument.as_expression()?)?;
            }
            Some(())
        }
    }
}
