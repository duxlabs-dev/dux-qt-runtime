//! What client and server say to each other, and what a request does.
//!
//! Ported from src/io/ipccomm.cpp and src/io/ipc.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::fmt;

use super::value::{IpcType, IpcValue};
use crate::qt::datastream::{Wire, encode, wire_struct, wire_variant};

/// The most arguments a function called over IPC may take.
pub const MAX_ARGUMENTS: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Kill,
    /// Describes all targets, one, or one member of one, depending on how much is given.
    Query(Query),
    Call(Call),
    Listen(Listen),
    ReadProperty(ReadProperty),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub target: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub target: String,
    pub function: String,
    pub arguments: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listen {
    pub target: String,
    pub signal: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadProperty {
    pub target: String,
    pub property: String,
}

wire_struct!(Query { target, name });
wire_struct!(Call { target, function, arguments });
wire_struct!(Listen { target, signal });
wire_struct!(ReadProperty { target, property });
wire_variant!(Command { 1 => Kill, 2 => Query(Query), 3 => Call(Call), 4 => Listen(Listen), 5 => ReadProperty(ReadProperty) });

/// A function that can be called over IPC. Types are named as [`IpcType::name`] does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WireFunction {
    pub name: String,
    pub return_type: String,
    /// Names and types.
    pub arguments: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WireProperty {
    pub name: String,
    pub type_name: String,
}

/// A signal with at most one argument, whose name and type are empty if there is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WireSignal {
    pub name: String,
    pub argument: String,
    pub argument_type: String,
}

/// What an `IpcHandler` offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WireTarget {
    pub name: String,
    pub functions: Vec<WireFunction>,
    pub properties: Vec<WireProperty>,
    pub signals: Vec<WireSignal>,
}

wire_struct!(WireFunction { name, return_type, arguments });
wire_struct!(WireProperty { name, type_name });
wire_struct!(WireSignal { name, argument, argument_type });
wire_struct!(WireTarget { name, functions, properties, signals });

impl fmt::Display for WireFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "function {}(", self.name)?;
        for (i, (name, type_name)) in self.arguments.iter().enumerate() {
            write!(f, "{}{name}: {type_name}", if i == 0 { "" } else { ", " })?;
        }
        write!(f, "): {}", self.return_type)
    }
}

impl fmt::Display for WireProperty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "property {}: {}", self.name, self.type_name)
    }
}

impl fmt::Display for WireSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.argument_type.as_str() {
            "" => write!(f, "signal {}()", self.name),
            type_name => write!(f, "signal {}({}: {type_name})", self.name, self.argument),
        }
    }
}

impl fmt::Display for WireTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "target {}", self.name)?;
        self.functions.iter().try_for_each(|function| write!(f, "\n  {function}"))?;
        self.properties.iter().try_for_each(|property| write!(f, "\n  {property}"))?;
        self.signals.iter().try_for_each(|signal| write!(f, "\n  {signal}"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryResponse {
    /// No config is loaded yet.
    NotReady,
    TargetNotFound,
    EntryNotFound,
    Targets(Vec<WireTarget>),
    Target(WireTarget),
    Function(WireFunction),
    Property(WireProperty),
}

wire_variant!(QueryResponse {
    1 => NotReady,
    2 => TargetNotFound,
    3 => EntryNotFound,
    4 => Targets(Vec<WireTarget>),
    5 => Target(WireTarget),
    6 => Function(WireFunction),
    7 => Property(WireProperty),
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgParseFailed {
    pub definition: WireFunction,
    pub is_count_mismatch: bool,
    /// The argument that could not be read, if there were enough.
    pub param_index: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completed {
    pub is_void: bool,
    pub return_value: String,
}

wire_struct!(ArgParseFailed { definition, is_count_mismatch, param_index });
wire_struct!(Completed { is_void, return_value });

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallResponse {
    NotReady,
    TargetNotFound,
    EntryNotFound,
    ArgParseFailed(ArgParseFailed),
    Completed(Completed),
}

wire_variant!(CallResponse {
    1 => NotReady,
    2 => TargetNotFound,
    3 => EntryNotFound,
    4 => ArgParseFailed(ArgParseFailed),
    5 => Completed(Completed),
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropertyResponse {
    NotReady,
    TargetNotFound,
    EntryNotFound,
    Value(String),
}

wire_variant!(PropertyResponse { 1 => NotReady, 2 => TargetNotFound, 3 => EntryNotFound, 4 => Value(String) });

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListenResponse {
    NotReady,
    TargetNotFound,
    EntryNotFound,
    Signal(String),
}

wire_variant!(ListenResponse { 1 => NotReady, 2 => TargetNotFound, 3 => EntryNotFound, 4 => Signal(String) });

/// The `IpcHandler`s of the loaded config.
pub trait IpcRegistry {
    /// All targets, by name.
    fn targets(&self) -> Vec<WireTarget>;

    fn target(&self, name: &str) -> Option<WireTarget> {
        self.targets().into_iter().find(|t| t.name == name)
    }

    /// Calls a function a target was said to have, with as many arguments as it takes and of their types.
    fn call(&mut self, target: &str, function: &str, arguments: Vec<IpcValue>) -> IpcValue;

    /// Reads a property a target was said to have.
    fn read_property(&mut self, target: &str, property: &str) -> IpcValue;
}

/// What becomes of a request that was answered.
pub enum Answer {
    /// Sent to the client, which is all there is to say.
    Reply(Vec<u8>),
    /// The client waits for a signal.
    Listen(Listen),
    Exit,
}

impl Answer {
    fn reply(message: &impl Wire) -> Self {
        Self::Reply(encode(message))
    }
}

/// Does what a command asks for. Without a registry, no config is loaded.
pub fn answer(command: Command, registry: Option<&mut dyn IpcRegistry>) -> Answer {
    match command {
        Command::Kill => Answer::Exit,
        Command::Query(query) => Answer::reply(&answer_query(&query, registry.as_deref())),
        Command::Call(call) => Answer::reply(&answer_call(&call, registry)),
        Command::ReadProperty(read) => Answer::reply(&answer_read(&read, registry)),
        Command::Listen(listen) => {
            let Some(registry) = registry else { return Answer::reply(&ListenResponse::NotReady) };
            let Some(target) = registry.target(&listen.target) else {
                return Answer::reply(&ListenResponse::TargetNotFound);
            };
            if target.signals.iter().any(|s| s.name == listen.signal) {
                Answer::Listen(listen)
            } else {
                Answer::reply(&ListenResponse::EntryNotFound)
            }
        }
    }
}

fn answer_query(query: &Query, registry: Option<&dyn IpcRegistry>) -> QueryResponse {
    let Some(registry) = registry else { return QueryResponse::NotReady };
    if query.target.is_empty() {
        return QueryResponse::Targets(registry.targets());
    }
    let Some(target) = registry.target(&query.target) else { return QueryResponse::TargetNotFound };
    if query.name.is_empty() {
        return QueryResponse::Target(target);
    }
    if let Some(function) = target.functions.into_iter().find(|f| f.name == query.name) {
        return QueryResponse::Function(function);
    }
    match target.properties.into_iter().find(|p| p.name == query.name) {
        Some(property) => QueryResponse::Property(property),
        None => QueryResponse::EntryNotFound,
    }
}

fn answer_call(call: &Call, registry: Option<&mut dyn IpcRegistry>) -> CallResponse {
    let Some(registry) = registry else { return CallResponse::NotReady };
    let Some(target) = registry.target(&call.target) else { return CallResponse::TargetNotFound };
    let Some(definition) = target.functions.into_iter().find(|f| f.name == call.function) else {
        return CallResponse::EntryNotFound;
    };
    if definition.arguments.len() != call.arguments.len() {
        return CallResponse::ArgParseFailed(ArgParseFailed { definition, is_count_mismatch: true, param_index: 0 });
    }

    let mut arguments = Vec::with_capacity(call.arguments.len());
    for (i, ((_, type_name), text)) in definition.arguments.iter().zip(&call.arguments).enumerate() {
        match IpcType::from_name(type_name).and_then(|t| t.parse(text)) {
            Some(value) => arguments.push(value),
            None => {
                let param_index = i as u8;
                let failed = ArgParseFailed { definition, is_count_mismatch: false, param_index };
                return CallResponse::ArgParseFailed(failed);
            }
        }
    }
    let result = registry.call(&call.target, &call.function, arguments);
    let is_void = definition.return_type == IpcType::Void.name();
    CallResponse::Completed(Completed { is_void, return_value: result.to_string() })
}

fn answer_read(read: &ReadProperty, registry: Option<&mut dyn IpcRegistry>) -> PropertyResponse {
    let Some(registry) = registry else { return PropertyResponse::NotReady };
    let Some(target) = registry.target(&read.target) else { return PropertyResponse::TargetNotFound };
    if !target.properties.iter().any(|p| p.name == read.property) {
        return PropertyResponse::EntryNotFound;
    }
    PropertyResponse::Value(registry.read_property(&read.target, &read.property).to_string())
}
