import QtQuick
QtObject { property var a: Named.n; property Versioned v: Versioned {} property Other o: Other {} property Hidden h: Hidden {} property NoVersion m: NoVersion {} property Unlisted u: Unlisted {} property string l: Lib.f() + Lib.k; Component.onCompleted: console.log(a, v.s, o.s, h.s, m.s, u.s, l) }
