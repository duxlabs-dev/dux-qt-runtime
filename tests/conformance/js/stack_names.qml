// What each kind of function is called in a stack.
import QtQuick
Item { id: r
 property var a: new Error("x").stack
 property var b: { const f = () => new Error("x").stack; return f() }
 property var c: { return (function() { return new Error("x").stack })() }
 property var d: r.g()
 property var e: ({ get q() { return new Error("x").stack }, m() { return new Error("x").stack } })
 anchors.leftMargin: { console.log("anchors", new Error("x").stack); return 1 }
 property Item it: Item { width: { console.log("width", new Error("x").stack); return 1 } }
 function g() { return new Error("x").stack }
 signal foo()
 onFoo: { console.log("onFoo", new Error("x").stack) }
 onAChanged: console.log("onA", new Error("x").stack)
 Connections { target: r; function onFoo() { console.log("con", new Error("x").stack) } }
 Timer { interval: 1; running: true; onTriggered: { console.log("timer", new Error("x").stack); Qt.quit() } }
 Component.onCompleted: { console.log(a); console.log(b); console.log(c); console.log(d); console.log(e.q); console.log(e.m()); console.log(new Error("x").stack); foo(); a = 1; a = Qt.binding(() => new Error("x").stack); console.log(a); a = Qt.binding(function() { return new Error("x").stack }); console.log(a); a = Qt.binding(function n() { return new Error("x").stack }); console.log(a); [1].forEach(() => console.log(new Error("x").stack)); Qt.callLater(() => console.log("later", new Error("x").stack)); const fn = () => new Error("x").stack; console.log(fn()); console.log(eval("new Error('x').stack")) }
}
