//! What a compiled document says.
//!
//! The compiler builds a [`Tree`], and everything after it reads a [`Unit`]: the same as one block of bytes. The records
//! are the same types in both. They own their names in a tree and borrow them from a unit.
//!
//! A unit depends only on its own source: other files and native types are looked up when it is linked. That is what
//! makes it cacheable by content. Indices are positions in the vectors of the same unit.

use std::sync::Arc;

pub use crate::block::Unit;
pub use crate::program::{Ops, Span};

/// A string of a [`Tree`].
pub type Name = Arc<str>;

/// The minor version of `import QtQuick 2`, which names none.
pub const ANY_MINOR: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub url: Name,
    /// `pragma Singleton`.
    pub singleton: bool,
    /// Other `pragma`s, such as `ComponentBehavior` with `Bound`.
    pub pragmas: Vec<(Name, Vec<Name>)>,
    /// Of a `.js` file. Such a unit has imports and one function, and no objects or components.
    pub script: Option<Script>,
    pub imports: Vec<Import>,
    /// In the order they are written, so that the objects below one are the ones right after it, up to its `end`.
    pub objects: Vec<Object>,
    /// The document is `components[0]`. Inline components and `Component {}` bodies follow.
    pub components: Vec<Component>,
    pub functions: Vec<Function>,
    /// `psychoscript::CompiledFunctions` for `functions`, by the same index. The host slot of a free name is its
    /// position in `free` after [`Tree::first_slot`].
    pub code: Arc<[u8]>,
}

impl Tree {
    /// Where the free names of `function` start among those of all functions: the bytecode numbers them through.
    /// The one past the last function gives their count.
    pub fn first_slot(&self, function: usize) -> usize {
        self.functions[..function].iter().map(|f| f.free.len()).sum()
    }
}

/// A `.js` file. `functions[0]` runs its statements and returns an object with an accessor for each member, so that
/// what a function of the script assigns is seen by its importers, and the other way round. Those of a library after it
/// are functions it declares, for compiled code to call. They have no bytecode of their own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Script<N = Name> {
    /// `.pragma library`: one instance for all importers, without a component to look names up in.
    pub library: bool,
    /// Its top-level functions, variables and classes.
    pub members: Vec<N>,
    /// Its statements use `this`, the global object. What they leave there is for others, who don't name the script.
    pub uses_this: bool,
    /// Of an `.mjs` file. `functions[0]` is a generator then, which yields the accessors of the exports first and runs
    /// the module's statements after that.
    pub module: Option<Module<N>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Module<N = Name> {
    /// Names it imports, by the number of the import.
    pub needs: Vec<(u32, N)>,
    /// The imports of `export * from`.
    pub stars: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Import<N = Name> {
    pub kind: ImportKind<N>,
    pub version: Option<(u32, u32)>,
    pub alias: Option<N>,
    pub pos: Pos,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportKind<N = Name> {
    /// `import QtQuick`.
    Module(N),
    /// `import "../Widgets"`.
    Directory(N),
    /// `import "util.js" as Util`.
    Script(N),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Component<N = Name> {
    /// Of an inline component.
    pub name: Option<N>,
    pub root: u32,
    /// The component whose body this one is written in: its ids and root are in scope here too.
    pub outer: Option<u32>,
    /// Ids declared in this component's own objects, not in those of nested components.
    ///
    /// Only the engine knows which other objects are components, for being assigned to a property of type `Component`.
    /// The ids of such an object `o` are those here whose object is in `o..objects[o].end`, and are then not this
    /// component's. That is also why a name can be here twice: an error only if both end up in one component.
    pub ids: Vec<(N, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TypeName<N = Name> {
    /// `Controls` in `Controls.Button`: an import's alias, or a type with an inline component.
    pub qualifier: Option<N>,
    /// `list<T>` for a list, where a parameter or a function's result has one.
    pub name: N,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object<N = Name> {
    pub ty: TypeName<N>,
    pub component: u32,
    /// Position in the component's `ids`.
    pub id: Option<u32>,
    /// One past the last object written inside this one.
    pub end: u32,
    pub pos: Pos,
    pub properties: Vec<Property<N>>,
    pub signals: Vec<Signal<N>>,
    /// Indices of functions, which know their names.
    pub methods: Vec<u32>,
    pub enums: Vec<(N, Vec<(N, i32)>)>,
    /// In source order.
    pub bindings: Vec<Binding<N>>,
}

/// An object without its members.
#[derive(Clone, Debug, PartialEq)]
pub struct Place<N = Name> {
    pub ty: TypeName<N>,
    pub component: u32,
    pub id: Option<u32>,
    pub end: u32,
    pub pos: Pos,
}

/// What stands before the objects of a document.
#[derive(Clone, Debug, PartialEq)]
pub struct Head<N = Name> {
    pub url: N,
    pub singleton: bool,
    pub pragmas: Vec<(N, Vec<N>)>,
    pub script: Option<Script<N>>,
    pub imports: Vec<Import<N>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Property<N = Name> {
    pub name: N,
    pub ty: PropertyType<N>,
    pub readonly: bool,
    /// `readonly` with a literal, which it has for good.
    pub fixed: bool,
    pub required: bool,
    pub default: bool,
    pub is_final: bool,
    pub is_virtual: bool,
    pub is_override: bool,
    /// `id`, `id.property` or `id.group.property`.
    pub alias: Option<Vec<N>>,
    pub pos: Pos,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PropertyType<N = Name> {
    Alias,
    /// A redeclared `required property` of a base type: `required width`.
    Inherited,
    Named(TypeName<N>),
    /// `list<T>`.
    List(TypeName<N>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Signal<N = Name> {
    pub name: N,
    pub params: Vec<(N, Option<TypeName<N>>)>,
    pub pos: Pos,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Binding<N = Name> {
    /// `width`, or `onClicked` for a handler. Empty for objects of the default property.
    pub name: N,
    pub pos: Pos,
    pub value: Bound<N>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Bound<N = Name> {
    Bool(bool),
    Number(f64),
    /// Also an enum's or a colour's literal text: its property's type decides.
    String(N),
    Null,
    Undefined,
    /// `qsTr("...")` and `qsTrId`: retranslated when the language changes.
    Translation(Box<Translation<N>>),
    /// An expression or block, evaluated again when something it read changes.
    Script(u32),
    /// The body of an `on<Signal>` handler. A handler written as a function has that function's parameters.
    ///
    /// The name alone doesn't tell a handler from a property named like one, such as `onPrimary`. An expression here
    /// returns its value, so it can be such a property's binding. A literal is no `Handler`; for a signal it is Qt's
    /// error "Cannot assign a value to a signal (expecting a script to be run)".
    Handler(u32),
    /// The body of a `Component {}` is the only object of its default property, and in a component of its own.
    Object(u32),
    List(Vec<Bound<N>>),
    /// `font { bold: true }` and `font.bold: true`, or an attached type's: `Layout.fillWidth: true`.
    Group(Vec<Binding<N>>),
    /// The `id` of the group it is in: a position in the component's `ids`, which name the object around the group.
    Id(u32),
    /// `NumberAnimation on x {}`, `Behavior on x {}`.
    On(u32),
}

/// Only translation bindings need these three strings.
#[derive(Clone, Debug, PartialEq)]
pub struct Translation<N = Name> {
    pub context: N,
    pub text: N,
    pub comment: N,
    pub plural: i32,
    pub id: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Function {
    /// Empty for a binding's expression.
    pub name: Name,
    pub kind: FunctionKind,
    pub params: Box<[Param]>,
    pub returns: Option<Box<TypeName>>,
    pub component: u32,
    pub object: u32,
    pub pos: Pos,
    /// Names the function uses and doesn't declare. The bytecode refers to them by position.
    pub free: Box<[Free]>,
    /// What stacks call it: a binding is the expression for its property.
    pub shown: Name,
    /// Where in the source the operations of `native` are that can fail or call, by their position in `ops`.
    pub places: Box<[(u32, Pos)]>,
    /// The same computation without the JS engine, for the expressions simple enough. One of two ops, a constant and
    /// `Return`, never changes.
    pub native: Option<Arc<Native>>,
    #[cfg(feature = "profile-qml")]
    pub rejection: Name,
    pub is_generator: bool,
    /// Uses `arguments`, for handlers without named parameters.
    pub uses_arguments: bool,
    /// A binding whose value is a function written there.
    pub gives_function: bool,
    /// A function without a `return` that has a value.
    pub gives_nothing: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FunctionKind {
    /// Gives the value of its expression. A block without `return` gives its completion value, as JavaScript's `eval`
    /// would: that of the last expression statement run, roughly.
    #[default]
    Binding,
    /// A handler that isn't a function: its signal's parameters come before all else in the lookup of free names.
    Handler,
    /// A handler written as a function, called with the signal's arguments.
    HandlerFunction,
    Method,
    /// All of a `.js` file.
    Script,
    /// One declared in a `.js` file.
    Declared,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param<N = Name> {
    /// Empty for a pattern, which the bytecode takes apart.
    pub name: N,
    pub ty: Option<TypeName<N>>,
}

/// A function without its code and the names in it: all of it but `free` and `native`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline<N = Name> {
    pub name: N,
    pub kind: FunctionKind,
    pub params: Box<[Param<N>]>,
    pub returns: Option<Box<TypeName<N>>>,
    pub component: u32,
    pub object: u32,
    pub pos: Pos,
    #[cfg(feature = "profile-qml")]
    pub rejection: N,
    pub is_generator: bool,
    pub uses_arguments: bool,
    pub gives_function: bool,
    pub gives_nothing: bool,
}

/// Every name not declared in the function, globals such as `Math` included. `a as T` is a call of the free name
/// [`AS`].
#[derive(Clone, Debug, PartialEq)]
pub struct Free<N = Name> {
    pub name: N,
    /// The id it surely is: component and position in its `ids`. The rest is looked up at link time, in this order:
    /// ids outwards, the scope object, each enclosing component's root, types and script imports, globals.
    pub id: Option<(u32, u32)>,
    pub written: bool,
}

/// `$as(value, type)` is what `value as type` compiles to: the value, or null when it isn't of the type.
pub const AS: &str = "$as";

/// The free name a library's first function assigns when an importer gives one of its compiled functions' names another
/// value.
pub const REPLACED: &str = "$replaced";

/// A stack program over engine values. It gives what the bytecode would, see [`crate::native`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Native<N = Name> {
    pub ops: Vec<Op>,
    pub names: Vec<N>,
    pub strings: Vec<N>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Number(f64),
    Bool(bool),
    /// Position in `strings`.
    String(u32),
    Null,
    Undefined,
    /// Position in the function's `free`.
    Load(u32),
    /// Pops an object, pushes its property. Position in `names`.
    Get(u32),
    /// `?.`: undefined for a null or undefined object, and jumps to the end of the chain.
    GetOptional(u32, u32),
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Neg,
    Plus,
    Not,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    StrictEq,
    StrictNe,
    /// Targets are positions in `ops`.
    Jump(u32),
    /// The only jump back: to the start of a loop.
    Loop(u32),
    /// Hands a run that had no effect yet to the bytecode, for a statement that isn't compiled.
    Leave,
    /// Pops the condition.
    JumpIfFalse(u32),
    /// `&&`, `||`, `??`: jump and keep the value, or pop it and go on.
    JumpIfFalsyKeep(u32),
    JumpIfTruthyKeep(u32),
    JumpIfNotNullishKeep(u32),
    /// A pure function and its argument count.
    Math(MathFn, u8),
    /// Pops a type, then a value. Pushes the value, or null when it isn't of the type.
    As,
    /// Pops a key, then an object: `a[b]`.
    Index,
    /// Pops undefined or null, pushes undefined and jumps. Leaves anything else: `a?.b(c)`, `a?.[b]`.
    SkipNullish(u32),
    /// Pushes a copy of the value this far from the bottom of the stack: a `const` of a block.
    Local(u32),
    Bit(BitFn),
    /// Calls a method: name in `names`, argument count. Pops the arguments, then the object, which is `this`.
    ///
    /// From the first call on, the evaluator has to finish what it began: nothing with an effect ever runs twice.
    Call(u32, u8),
    /// Calls a free name, `f(x)`, by its position in `free` with this many arguments.
    CallFree(u32, u8),
    /// Pops a value and an object, assigns its named property and pushes the value.
    Set(u32),
    /// Assigns the top value to a free name.
    SetFree(u32),
    /// First op only. Repeat ops [1, end) for each integer from zero below argument 'bound'.
    /// The counter follows the formal parameters. The host must guard the entire program before running it.
    Counted(u32, u32),
    Pop,
    Return,
    /// Pop a run of values in source order into a fresh JavaScript array.
    Array(u32),
    /// As for Array, with a consecutive run of field names starting at the first index.
    Object(u32, u32),
    /// Copies the top value to a local, and leaves it.
    SetLocal(u32),
    Dup,
    TypeOf,
    /// `String(value)`.
    Text,
    /// `typeof` of a free name, which need not exist.
    TypeOfFree(u32),
    /// Pops a value, a key and an object, assigns and pushes the value.
    SetIndex,
    Throw,
    /// `new f(x)`: pops the arguments, then the class.
    New(u8),
    /// Calls a value: pops the arguments, then the function.
    CallValue(u8),
    /// Looks up the method of the object on the stack before the arguments are computed, and pushes it.
    Callee(u32),
    CalleeFree(u32),
    /// The calls for those. They pop the arguments, the method, and the object.
    CallHeld(u32, u8),
    CallFreeHeld(u32, u8),
    /// From here to its `EndTry` an error jumps, with the stack as it is now.
    Try(u32),
    EndTry,
    /// Source and flags in `strings`.
    RegExp(u32, u32),
    /// Find the first plain record with a field strictly equal to the local
    /// on the stack. The operands name the array property and the field.
    FindField(u32, u32),
    /// Original Date constructor with no arguments or one numeric argument.
    NewDate(u32, u8),
}

/// Operators on 32 bit integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitFn {
    And,
    Or,
    Xor,
    Shl,
    /// `>>`.
    Shr,
    /// `>>>`.
    UShr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathFn {
    Abs,
    Ceil,
    Floor,
    Round,
    Trunc,
    Sign,
    Sqrt,
    Pow,
    Min,
    Max,
    Sin,
    Cos,
    Tan,
    Atan,
    Atan2,
    Exp,
    Log,
    Hypot,
}
