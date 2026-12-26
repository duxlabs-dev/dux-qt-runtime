//! QDataStream's binary format, big endian, as Qt 6 writes it by default.

use super::time::DateTime;

/// Longest string or list a peer may announce. Anything beyond is an attack or a broken stream.
const MAX_LENGTH: u32 = 64 << 20;
const NULL_LENGTH: u32 = u32::MAX;
const NULL_DAY: i64 = i64::MIN;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// The data ends within a value. More may still arrive.
    Incomplete,
    /// No further data can make this a value.
    Invalid,
}

pub type Result<T> = std::result::Result<T, ReadError>;

/// A type with stream operators.
pub trait Wire: Sized {
    fn write(&self, out: &mut Vec<u8>);
    fn read(input: &mut Reader<'_>) -> Result<Self>;
}

pub struct Reader<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    pub fn position(&self) -> usize {
        self.position
    }

    pub fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self.position.checked_add(length).ok_or(ReadError::Invalid)?;
        let bytes = self.data.get(self.position..end).ok_or(ReadError::Incomplete)?;
        self.position = end;
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| ReadError::Invalid)
    }

    pub fn get<T: Wire>(&mut self) -> Result<T> {
        T::read(self)
    }
}

pub fn encode<T: Wire>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    value.write(&mut out);
    out
}

pub fn decode<T: Wire>(data: &[u8]) -> Result<T> {
    T::read(&mut Reader::new(data))
}

macro_rules! integers {
    ($($type:ty)*) => {$(
        impl Wire for $type {
            fn write(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_be_bytes());
            }

            fn read(input: &mut Reader<'_>) -> Result<Self> {
                input.array().map(<$type>::from_be_bytes)
            }
        }
    )*};
}

integers!(u8 i32 u32 i64);

impl Wire for bool {
    fn write(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }

    fn read(input: &mut Reader<'_>) -> Result<Self> {
        input.get::<u8>().map(|b| b != 0)
    }
}

/// A QString. A null one reads as empty.
impl Wire for String {
    fn write(&self, out: &mut Vec<u8>) {
        let length = self.encode_utf16().count() * 2;
        (length as u32).write(out);
        out.extend(self.encode_utf16().flat_map(u16::to_be_bytes));
    }

    fn read(input: &mut Reader<'_>) -> Result<Self> {
        let length: u32 = input.get()?;
        if length == NULL_LENGTH {
            return Ok(String::new());
        }
        if length > MAX_LENGTH || !length.is_multiple_of(2) {
            return Err(ReadError::Invalid);
        }
        let (units, _) = input.take(length as usize)?.as_chunks();
        let units: Vec<u16> = units.iter().map(|b| u16::from_be_bytes(*b)).collect();
        Ok(String::from_utf16_lossy(&units))
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn write(&self, out: &mut Vec<u8>) {
        (self.len() as u32).write(out);
        self.iter().for_each(|item| item.write(out));
    }

    fn read(input: &mut Reader<'_>) -> Result<Self> {
        let length: u32 = input.get()?;
        if length > MAX_LENGTH {
            return Err(ReadError::Invalid);
        }
        // Grown as items arrive, so a false length costs nothing.
        (0..length).map(|_| input.get()).collect()
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn write(&self, out: &mut Vec<u8>) {
        self.0.write(out);
        self.1.write(out);
    }

    fn read(input: &mut Reader<'_>) -> Result<Self> {
        Ok((input.get()?, input.get()?))
    }
}

/// A QDateTime, written as a local time. An invalid one reads as the epoch.
impl Wire for DateTime {
    fn write(&self, out: &mut Vec<u8>) {
        const LOCAL_TIME: u8 = 0;
        let (day, ms) = self.julian();
        day.write(out);
        ms.write(out);
        LOCAL_TIME.write(out);
    }

    fn read(input: &mut Reader<'_>) -> Result<Self> {
        let day: i64 = input.get()?;
        let ms: u32 = input.get()?;
        let spec: u8 = input.get()?;
        // A time with an offset is local to it, and the offset follows. Zones aren't read.
        let offset = match spec {
            2 => Some(input.get::<i32>()?),
            0 | 1 => None,
            _ => return Err(ReadError::Invalid),
        };
        if day == NULL_DAY || ms == u32::MAX {
            return Ok(Self::default());
        }
        Ok(match (spec, offset) {
            (0, _) => Self::from_julian(day, ms),
            (_, offset) => {
                let utc = Self::from_utc_julian(day, ms);
                Self(utc.0.saturating_sub(i64::from(offset.unwrap_or(0)) * 1000))
            }
        })
    }
}

/// Stream operators for a struct whose fields are streamed in order.
macro_rules! wire_struct {
    ($name:ty { $($field:ident),* $(,)? }) => {
        impl $crate::qt::datastream::Wire for $name {
            fn write(&self, _out: &mut Vec<u8>) {
                $($crate::qt::datastream::Wire::write(&self.$field, _out);)*
            }

            fn read(_input: &mut $crate::qt::datastream::Reader<'_>) -> $crate::qt::datastream::Result<Self> {
                $(let $field = _input.get()?;)*
                Ok(Self { $($field),* })
            }
        }
    };
}
pub(crate) use wire_struct;

/// Stream operators for a `std::variant`: the index of the alternative, then its value. Index 0 is the empty
/// alternative, which stands for anything unknown, so it reads as an error.
macro_rules! wire_variant {
    ($name:ident { $($index:literal => $variant:ident $(($type:ty))?),* $(,)? }) => {
        impl $crate::qt::datastream::Wire for $name {
            fn write(&self, out: &mut Vec<u8>) {
                match self {
                    $(wire_variant!(@pattern $name $variant value $(($type))?) => {
                        out.push($index);
                        $($crate::qt::datastream::Wire::write(value as &$type, out);)?
                    })*
                }
            }

            fn read(input: &mut $crate::qt::datastream::Reader<'_>) -> $crate::qt::datastream::Result<Self> {
                match input.get::<u8>()? {
                    $($index => Ok(Self::$variant $((input.get::<$type>()?))?),)*
                    _ => Err($crate::qt::datastream::ReadError::Invalid),
                }
            }
        }
    };
    (@pattern $name:ident $variant:ident $value:ident ($type:ty)) => { $name::$variant($value) };
    (@pattern $name:ident $variant:ident $value:ident) => { $name::$variant };
}
pub(crate) use wire_variant;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_utf16_with_a_byte_length() {
        assert_eq!(encode(&"aé".to_owned()), [0, 0, 0, 4, 0, b'a', 0, 0xe9]);
        assert_eq!(decode::<String>(&[0xff; 4]), Ok(String::new()));
        assert_eq!(decode::<String>(&[0, 0, 0, 4, 0, b'a']), Err(ReadError::Incomplete));
        assert_eq!(decode::<String>(&[0xff, 0xff, 0xff, 0xf0]), Err(ReadError::Invalid));
    }

    #[test]
    fn a_false_list_length_is_incomplete_not_an_allocation() {
        assert_eq!(decode::<Vec<String>>(&[3, 0, 0, 0]), Err(ReadError::Incomplete));
    }

    #[test]
    fn times_round_trip() {
        let time = DateTime(1_766_750_000_123);
        assert_eq!(decode(&encode(&time)), Ok(time));
    }
}
