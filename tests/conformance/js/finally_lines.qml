import QtQuick
Item {
    id: r
    property list<string> names: ["x", "y"]
    function k(x) {
        return x
    }
    function show(v) { try { return String(v) } catch (e) { return "?" } }
    function log(...all) { console.log(all.map(x => show(x)).join(" ")) }
    function a() {
        try {
            throw "a"
        } finally {
            k(1)
        }
    }
    function b() {
        try {
            throw "b"
        } finally {
            [1].map(x => x)
        }
    }
    function c() {
        try {
            throw "c"
        } finally {
            log(1)
        }
    }
    function d1() {
        try {
            throw names
        } finally {
            let x = 1
        }
    }
    function f() {
        try {
            throw "f"
        } finally {
            for (let i = 0; i < 2; i++)
                k(i)
            names[0] = "z"
        }
    }
    function g() {
        try {
            throw null?.n
        } finally {
            names[0] = "a"
        }
    }
    Timer { interval: 10; running: true; onTriggered: r.a() }
    Timer { interval: 20; running: true; onTriggered: r.b() }
    Timer { interval: 30; running: true; onTriggered: r.c() }
    Timer { interval: 40; running: true; onTriggered: r.d1() }
    Timer { interval: 60; running: true; onTriggered: r.f() }
    Timer { interval: 70; running: true; onTriggered: r.g() }
    Timer { interval: 120; running: true; onTriggered: Qt.quit() }
}
