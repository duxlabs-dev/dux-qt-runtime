// Ported from src/xkb of dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::coerce::to_int32;
use kbvm::Keysym;

pub(super) fn register(e: &Engine) {
    e.register("Quickshell.Xkb", &["QtQml"], &[("Xkb", &XKB)]);
}

fn number(a: &[Value]) -> u32 {
    to_int32(arg(a, 0).number()) as u32
}

fn from_name(name: &str) -> u32 {
    let name = name.split_once('\0').map_or(name, |(prefix, _)| prefix);
    // XKB accepts up to eight hex digits and only 29 bits of keysym data.
    match name.as_bytes() {
        [b'U' | b'u', digits @ ..] if digits.len() > 8 && digits.iter().all(u8::is_ascii_hexdigit) => return 0,
        [b'0', b'x' | b'X', digits @ ..] if digits.len() > 8 => return 0,
        _ => {}
    }
    Keysym::from_str_insensitive(name).filter(|s| s.0 <= 0x1fff_ffff).unwrap_or_default().0
}

fn change_case(sym: u32, upper: bool) -> u32 {
    match sym {
        // Unicode keysyms start at U+0100. Latin-1 has its own keysyms.
        0x0100_0000..=0x0100_00ff => sym,
        // XKB uses simple case mappings where Rust expands dotted I and Greek vowels with iota subscript.
        0x0100_0130 if !upper => b'i' as u32,
        0x0100_1f80..=0x0100_1f87 | 0x0100_1f90..=0x0100_1f97 | 0x0100_1fa0..=0x0100_1fa7 if upper => sym + 8,
        0x0100_1fb3 | 0x0100_1fc3 | 0x0100_1ff3 if upper => sym + 9,
        _ if upper => Keysym(sym).to_uppercase().0,
        _ => Keysym(sym).to_lowercase().0,
    }
}

class! {
    XKB "Xkb", mod xkb {
        kind: Kind::Singleton;
        methods {
            "name" => |_, a| {
                let sym = Keysym(number(a));
                Ok(Value::str(if sym.0 == 0 { "" } else { sym.name().unwrap_or_default() }))
            };
            "fromName" => |_, a| Ok(from_name(&arg(a, 0).text()).into());
            "lower" => |_, a| Ok(change_case(number(a), false).into());
            "upper" => |_, a| Ok(change_case(number(a), true).into());
            "fromUnicode" => |_, a| {
                let sym = char::from_u32(number(a)).map(Keysym::from_char);
                Ok(sym.unwrap_or_default().0.into())
            };
        }
    }
}

#[test]
fn resolve_keysyms() {
    let o = crate::tests::qml(
        r#"import Quickshell.Xkb 1.0
Scope {
    property bool names: Xkb.name(0) === "" && Xkb.name(0xdead) === ""
        && Xkb.name(0x01000100) === "" && Xkb.name(0x0101f600) === ""
        && Xkb.name(0x01001eaf) === "abreveacute" && Xkb.name(0x61) === "a"
        && Xkb.name(0xff1b) === "Escape" && Xkb.name(0x5b) === "bracketleft"
        && Xkb.name(0x1008ff13) === "XF86AudioRaiseVolume"
    property bool lookup: Xkb.fromName("Escape") === 0xff1b && Xkb.fromName("escape") === 0xff1b
        && Xkb.fromName("bracketleft") === 0x5b && Xkb.fromName("BracketLeft") === 0x5b
        && Xkb.fromName("not_a_keysym") === 0 && Xkb.fromName("") === 0
        && Xkb.fromName("0x1fffffff") === 0x1fffffff && Xkb.fromName("0x20000000") === 0
        && Xkb.fromName("U000000041") === 0 && Xkb.fromName("0x000000041") === 0
        && Xkb.fromName("U1F600") === 0x0101f600
    property bool casing: Xkb.lower(0x41) === 0x61 && Xkb.upper(0x61) === 0x41
        && Xkb.lower(0xff1b) === 0xff1b && Xkb.upper(0xff1b) === 0xff1b
        && Xkb.lower(0) === 0 && Xkb.upper(0) === 0
        && Xkb.lower(0x01000041) === 0x01000041 && Xkb.lower(0x01000130) === 0x69
        && Xkb.upper(0x01001f80) === 0x01001f88 && Xkb.upper(0x01001ff3) === 0x01001ffc
    property bool unicode: Xkb.fromUnicode(0x61) === 0x61 && Xkb.fromUnicode(0x1f600) === 0x0101f600
        && Xkb.fromUnicode(0x110000) === 0 && Xkb.fromUnicode(0) === 0
        && Xkb.fromUnicode(0xd800) === 0 && Xkb.fromUnicode(0xdfff) === 0
        && Xkb.fromUnicode(0xfdd0) === 0x0100fdd0 && Xkb.fromUnicode(0xffff) === 0x0100ffff
}"#,
    );
    for property in ["names", "lookup", "casing", "unicode"] {
        assert!(o.get_named(property).unwrap().truthy(), "{property}");
    }
}
