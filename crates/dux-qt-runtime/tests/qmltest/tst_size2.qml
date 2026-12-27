import QtQuick
import QtTest
Item { width: 77; height: 33; Text { text: "x" } TestCase { name: "Size2"; when: windowShown; function test_a() { const w = Window.window; console.log(w.width, w.height, parent.width); parent.width = 90; wait(50); console.log(w.width); w.width = 120; wait(50); console.log(parent.width, w.width) } } }
