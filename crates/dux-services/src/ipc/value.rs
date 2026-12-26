//! Values that cross the wire, which they do as text.
//!
//! Ported from src/io/ipc.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::fmt;

use crate::qt::color::Color;
use crate::qt::text::{number, to_double, to_int};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpcType {
    Void,
    String,
    Int,
    Bool,
    Real,
    Color,
}

impl IpcType {
    const ALL: [Self; 6] = [Self::Void, Self::String, Self::Int, Self::Bool, Self::Real, Self::Color];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Void => "void",
            Self::String => "string",
            Self::Int => "int",
            Self::Bool => "bool",
            Self::Real => "real",
            Self::Color => "color",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }

    /// Reads an argument given on a command line.
    pub fn parse(self, text: &str) -> Option<IpcValue> {
        match self {
            Self::Void => None,
            Self::String => Some(IpcValue::String(text.to_owned())),
            Self::Int => to_int(text).map(IpcValue::Int),
            Self::Bool => match text {
                "true" => Some(IpcValue::Bool(true)),
                "false" => Some(IpcValue::Bool(false)),
                _ => to_int(text).map(|v| IpcValue::Bool(v != 0)),
            },
            Self::Real => to_double(text).map(IpcValue::Real),
            // A # starts a comment in most shells, so it may be left out.
            Self::Color => Color::parse(text)
                .or_else(|| if text.starts_with('#') { None } else { Color::parse(&format!("#{text}")) })
                .map(IpcValue::Color),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum IpcValue {
    Void,
    String(String),
    Int(i32),
    Bool(bool),
    Real(f64),
    Color(Color),
}

impl fmt::Display for IpcValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Void => Ok(()),
            Self::String(value) => f.write_str(value),
            Self::Int(value) => value.fmt(f),
            Self::Bool(value) => value.fmt(f),
            Self::Real(value) => f.write_str(&number(*value)),
            Self::Color(value) => f.write_str(&value.hex_argb()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_convert_as_in_qt() {
        let convert = |t: IpcType, text| t.parse(text).map(|v| v.to_string());
        assert_eq!(convert(IpcType::Int, "-12").as_deref(), Some("-12"));
        assert_eq!(convert(IpcType::Int, "1.5"), None);
        assert_eq!(convert(IpcType::Bool, "2").as_deref(), Some("true"));
        assert_eq!(convert(IpcType::Bool, "yes"), None);
        assert_eq!(convert(IpcType::Real, "0.1234567").as_deref(), Some("0.123457"));
        assert_eq!(convert(IpcType::Color, "f00").as_deref(), Some("#ffff0000"));
        assert_eq!(convert(IpcType::Color, "red").as_deref(), Some("#ffff0000"));
        assert_eq!(convert(IpcType::Color, "#red"), None);
        assert_eq!(convert(IpcType::Void, ""), None);
    }
}
