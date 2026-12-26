//! SPA pods, the values that PipeWire's protocol is made of.

/// What a pod has in front of its value: the size of that and its type.
const HEAD: usize = 8;
/// More than anything PipeWire sends.
const MAX_DEPTH: usize = 16;

const NONE: u32 = 1;
const BOOL: u32 = 2;
const ID: u32 = 3;
const INT: u32 = 4;
const LONG: u32 = 5;
const FLOAT: u32 = 6;
const DOUBLE: u32 = 7;
const STRING: u32 = 8;
const FRACTION: u32 = 11;
const ARRAY: u32 = 13;
const STRUCT: u32 = 14;
const OBJECT: u32 = 15;
const FD: u32 = 18;
const CHOICE: u32 = 19;

/// Which values a choice allows. The first item is always the preferred one.
pub const CHOICE_RANGE: u32 = 1;
pub const CHOICE_ENUM: u32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum Pod {
    None,
    Bool(bool),
    Id(u32),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    Fraction(u32, u32),
    /// The items all have the same type.
    Array(Vec<Pod>),
    Struct(Vec<Pod>),
    Object(Object),
    Choice(u32, Vec<Pod>),
    /// The index of a file descriptor that comes with the message.
    Fd(i64),
    /// A type that is only passed on.
    Other(u32, Vec<u8>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object {
    pub kind: u32,
    pub id: u32,
    pub properties: Vec<(u32, Pod)>,
}

impl Object {
    pub fn get(&self, key: u32) -> Option<&Pod> {
        self.properties.iter().find(|(other, _)| *other == key).map(|(_, value)| value)
    }
}

pub fn object(kind: u32, id: u32, properties: impl IntoIterator<Item = (u32, Pod)>) -> Pod {
    Pod::Object(Object { kind, id, properties: properties.into_iter().collect() })
}

pub fn string(text: &str) -> Pod {
    Pod::String(text.into())
}

/// PipeWire has unsigned numbers in signed pods.
pub fn uint(number: u32) -> Pod {
    Pod::Int(number as i32)
}

/// The properties of something: their count, and then keys and values.
pub fn dict<K: AsRef<str>, V: AsRef<str>>(entries: impl IntoIterator<Item = (K, V)>) -> Pod {
    let mut items = vec![Pod::Int(0)];
    for (key, value) in entries {
        items.extend([string(key.as_ref()), string(value.as_ref())]);
    }
    items[0] = Pod::Int(i32::try_from(items.len() / 2).unwrap_or_default());
    Pod::Struct(items)
}

impl Pod {
    /// The value itself, also if it comes as a choice.
    fn fixed(&self) -> &Self {
        match self {
            Self::Choice(_, items) => items.first().unwrap_or(&Self::None),
            pod => pod,
        }
    }

    pub fn bool(&self) -> Option<bool> {
        if let Self::Bool(value) = self.fixed() { Some(*value) } else { None }
    }

    pub fn id(&self) -> Option<u32> {
        if let Self::Id(value) = self.fixed() { Some(*value) } else { None }
    }

    pub fn int(&self) -> Option<i32> {
        if let Self::Int(value) = self.fixed() { Some(*value) } else { None }
    }

    pub fn float(&self) -> Option<f32> {
        if let Self::Float(value) = self.fixed() { Some(*value) } else { None }
    }

    pub fn object(&self) -> Option<&Object> {
        if let Self::Object(value) = self { Some(value) } else { None }
    }

    pub fn array(&self) -> &[Self] {
        if let Self::Array(items) = self { items } else { &[] }
    }

    /// The fields of a struct, one after the other.
    pub fn fields(&self) -> Fields<'_> {
        Fields(if let Self::Struct(items) = self { items.iter() } else { [].iter() })
    }

    fn kind(&self) -> u32 {
        match self {
            Self::None => NONE,
            Self::Bool(_) => BOOL,
            Self::Id(_) => ID,
            Self::Int(_) => INT,
            Self::Long(_) => LONG,
            Self::Float(_) => FLOAT,
            Self::Double(_) => DOUBLE,
            Self::String(_) => STRING,
            Self::Fraction(..) => FRACTION,
            Self::Array(_) => ARRAY,
            Self::Struct(_) => STRUCT,
            Self::Object(_) => OBJECT,
            Self::Choice(..) => CHOICE,
            Self::Fd(_) => FD,
            Self::Other(kind, _) => *kind,
        }
    }

    /// Adds it to a message, with what brings the next one to a multiple of 8.
    pub fn encode(&self, out: &mut Vec<u8>) {
        let start = out.len();
        out.extend([0; HEAD]);
        self.encode_value(out);
        let size = length(out.len() - start - HEAD);
        out[start..start + 4].copy_from_slice(&size.to_ne_bytes());
        out[start + 4..start + HEAD].copy_from_slice(&self.kind().to_ne_bytes());
        out.resize(start + (out.len() - start).next_multiple_of(8), 0);
    }

    fn encode_value(&self, out: &mut Vec<u8>) {
        match self {
            Self::None => {}
            Self::Bool(value) => out.extend(u32::from(*value).to_ne_bytes()),
            Self::Id(value) => out.extend(value.to_ne_bytes()),
            Self::Int(value) => out.extend(value.to_ne_bytes()),
            Self::Long(value) | Self::Fd(value) => out.extend(value.to_ne_bytes()),
            Self::Float(value) => out.extend(value.to_ne_bytes()),
            Self::Double(value) => out.extend(value.to_ne_bytes()),
            Self::String(value) => {
                out.extend(value.bytes().take_while(|byte| *byte != 0));
                out.push(0);
            }
            Self::Fraction(numerator, denominator) => {
                out.extend(numerator.to_ne_bytes());
                out.extend(denominator.to_ne_bytes());
            }
            Self::Array(items) => encode_items(items, out),
            Self::Struct(items) => items.iter().for_each(|item| item.encode(out)),
            Self::Object(object) => {
                out.extend(object.kind.to_ne_bytes());
                out.extend(object.id.to_ne_bytes());
                for (key, value) in &object.properties {
                    out.extend(key.to_ne_bytes());
                    out.extend([0; 4]);
                    value.encode(out);
                }
            }
            Self::Choice(kind, items) => {
                out.extend(kind.to_ne_bytes());
                out.extend([0; 4]);
                encode_items(items, out);
            }
            Self::Other(_, value) => out.extend(value),
        }
    }

    /// The first pod, and what follows it.
    pub fn decode(data: &[u8]) -> Option<(Self, &[u8])> {
        decode(data, 0)
    }
}

fn length(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

/// They have one header together.
fn encode_items(items: &[Pod], out: &mut Vec<u8>) {
    let start = out.len();
    out.extend([0; HEAD]);
    if let Some(first) = items.first() {
        first.encode_value(out);
        let size = length(out.len() - start - HEAD);
        out[start..start + 4].copy_from_slice(&size.to_ne_bytes());
        out[start + 4..start + HEAD].copy_from_slice(&first.kind().to_ne_bytes());
        items[1..].iter().for_each(|item| item.encode_value(out));
    }
}

fn number(data: &[u8]) -> Option<(u32, &[u8])> {
    data.split_first_chunk().map(|(number, rest)| (u32::from_ne_bytes(*number), rest))
}

fn head(data: &[u8]) -> Option<(usize, u32, &[u8])> {
    let (size, rest) = number(data)?;
    let (kind, rest) = number(rest)?;
    Some((size as usize, kind, rest))
}

fn decode(data: &[u8], depth: usize) -> Option<(Pod, &[u8])> {
    let (size, kind, rest) = head(data)?;
    let value = decode_value(kind, rest.get(..size)?, depth)?;
    // The last one may lack what follows it.
    Some((value, rest.get(size.checked_next_multiple_of(8)?..).unwrap_or_default()))
}

fn decode_items(data: &[u8], depth: usize) -> Option<Vec<Pod>> {
    let (size, kind, rest) = head(data)?;
    if size == 0 {
        return Some(Vec::new());
    }
    rest.chunks_exact(size).map(|item| decode_value(kind, item, depth + 1)).collect()
}

fn decode_value(kind: u32, data: &[u8], depth: usize) -> Option<Pod> {
    if depth > MAX_DEPTH {
        return None;
    }
    let long = || data.first_chunk().map(|bytes| i64::from_ne_bytes(*bytes));
    let word = || data.first_chunk::<4>().copied();
    Some(match kind {
        NONE => Pod::None,
        BOOL => Pod::Bool(number(data)?.0 != 0),
        ID => Pod::Id(number(data)?.0),
        INT => Pod::Int(i32::from_ne_bytes(word()?)),
        LONG => Pod::Long(long()?),
        FD => Pod::Fd(long()?),
        FLOAT => Pod::Float(f32::from_ne_bytes(word()?)),
        DOUBLE => Pod::Double(f64::from_ne_bytes(*data.first_chunk()?)),
        STRING => {
            let end = data.iter().position(|byte| *byte == 0)?;
            Pod::String(String::from_utf8_lossy(&data[..end]).into_owned())
        }
        FRACTION => {
            let (numerator, rest) = number(data)?;
            Pod::Fraction(numerator, number(rest)?.0)
        }
        ARRAY => Pod::Array(decode_items(data, depth)?),
        STRUCT => {
            let (mut items, mut rest) = (Vec::new(), data);
            while !rest.is_empty() {
                let item;
                (item, rest) = decode(rest, depth + 1)?;
                items.push(item);
            }
            Pod::Struct(items)
        }
        OBJECT => {
            let (kind, rest) = number(data)?;
            let (id, mut rest) = number(rest)?;
            let mut properties = Vec::new();
            while !rest.is_empty() {
                let (key, after_key) = number(rest)?;
                let value;
                (value, rest) = decode(value_after_flags(after_key)?, depth + 1)?;
                properties.push((key, value));
            }
            Pod::Object(Object { kind, id, properties })
        }
        CHOICE => {
            let (choice, rest) = number(data)?;
            Pod::Choice(choice, decode_items(value_after_flags(rest)?, depth)?)
        }
        kind => Pod::Other(kind, data.to_vec()),
    })
}

fn value_after_flags(data: &[u8]) -> Option<&[u8]> {
    number(data).map(|(_, rest)| rest)
}

/// Reads the fields of a struct. Each is None if there is none, or one of another type.
pub struct Fields<'a>(std::slice::Iter<'a, Pod>);

impl<'a> Fields<'a> {
    pub fn pod(&mut self) -> Option<&'a Pod> {
        self.0.next()
    }

    pub fn int(&mut self) -> Option<i32> {
        self.pod()?.int()
    }

    pub fn uint(&mut self) -> Option<u32> {
        self.int().map(|number| number as u32)
    }

    pub fn id(&mut self) -> Option<u32> {
        self.pod()?.id()
    }

    pub fn long(&mut self) -> Option<i64> {
        if let Pod::Long(value) = self.pod()? { Some(*value) } else { None }
    }

    pub fn fd(&mut self) -> Option<usize> {
        if let Pod::Fd(value) = self.pod()? { usize::try_from(*value).ok() } else { None }
    }

    /// Some of None for no string.
    pub fn string(&mut self) -> Option<Option<&'a str>> {
        match self.pod()? {
            Pod::String(text) => Some(Some(text)),
            Pod::None => Some(None),
            _ => None,
        }
    }

    pub fn dict(&mut self) -> Option<Vec<(&'a str, &'a str)>> {
        let mut fields = self.pod()?.fields();
        let count = fields.int()?;
        (0..count).map(|_| Some((fields.string()??, fields.string()?.unwrap_or_default()))).collect()
    }

    /// The ids and flags of the parameters that something has.
    pub fn parameters(&mut self) -> Option<Vec<(u32, u32)>> {
        let mut fields = self.pod()?.fields();
        let count = fields.int()?;
        (0..count).map(|_| Some((fields.id()?, fields.uint()?))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(pod: &Pod) -> Vec<u8> {
        let mut out = Vec::new();
        pod.encode(&mut out);
        out
    }

    fn sample() -> Pod {
        Pod::Struct(vec![
            Pod::None,
            Pod::Bool(true),
            Pod::Int(-3),
            Pod::Long(1 << 40),
            Pod::Double(0.5),
            string("seven77"),
            string(""),
            Pod::Fraction(1, 48000),
            Pod::Fd(2),
            Pod::Other(9, vec![1, 2, 3]),
            object(
                0x40002,
                2,
                [
                    (0x10008, Pod::Array(vec![Pod::Float(0.25), Pod::Float(1.0), Pod::Float(0.5)])),
                    (0x10009, Pod::Choice(CHOICE_RANGE, vec![Pod::Int(2), Pod::Int(1), Pod::Int(8)])),
                    (4, Pod::Array(Vec::new())),
                ],
            ),
            dict([("a", "b")]),
        ])
    }

    #[test]
    fn comes_back_as_it_was() {
        let bytes = encoded(&sample());
        assert_eq!(bytes.len() % 8, 0);
        assert_eq!(Pod::decode(&bytes), Some((sample(), &[][..])));
    }

    #[test]
    fn has_the_layout_of_spa() {
        let pod = object(0x40002, 2, [(0x10004, Pod::Bool(true))]);
        let words: Vec<u32> = encoded(&pod).as_chunks().0.iter().map(|word| u32::from_ne_bytes(*word)).collect();
        assert_eq!(words, [32, 15, 0x40002, 2, 0x10004, 0, 4, 2, 1, 0]);
        let array = encoded(&Pod::Array(vec![Pod::Id(3), Pod::Id(4), Pod::Id(5)]));
        let words: Vec<u32> = array.as_chunks().0.iter().map(|word| u32::from_ne_bytes(*word)).collect();
        assert_eq!(words, [20, 13, 4, 3, 3, 4, 5, 0]);
    }

    #[test]
    fn broken_ones_are_refused() {
        let bytes = encoded(&sample());
        for end in 0..bytes.len() {
            assert_eq!(Pod::decode(&bytes[..end]), None, "{end}");
        }
        // Any changed byte gives some value or none, but no panic.
        for at in 0..bytes.len() {
            for value in [0, 1, 7, 13, 0x7f, 0xff] {
                let mut bytes = bytes.clone();
                bytes[at] = value;
                _ = Pod::decode(&bytes);
            }
        }
        let mut deep = Pod::None;
        for _ in 0..100 {
            deep = Pod::Struct(vec![deep]);
        }
        assert_eq!(Pod::decode(&encoded(&deep)), None);
    }

    #[test]
    fn fields_are_read_one_after_the_other() {
        let pod = Pod::Struct(vec![uint(u32::MAX), dict([("k", "v")]), Pod::None, string("x")]);
        let mut fields = pod.fields();
        assert_eq!(fields.uint(), Some(u32::MAX));
        assert_eq!(fields.dict(), Some(vec![("k", "v")]));
        assert_eq!(fields.string(), Some(None));
        assert_eq!(fields.int(), None);
        assert_eq!(fields.string(), None);
    }
}
