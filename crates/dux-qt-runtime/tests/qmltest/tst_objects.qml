import QtQuick
import QtTest
TestCase {
    id: tc; name: "Objects"
    Component { id: c; Item { Component.onDestruction: console.log("destroyed", objectName) } }
    Component { id: w; QtObject { required property int must } }
    function cleanup() { console.log("cleanup") }
    function test_temporary() { const o = createTemporaryObject(c, tc, { objectName: "t" }); verify(o); compare(o.parent, tc); compare(o.objectName, "t") }
    function test_qml() { const o = createTemporaryQmlObject("import QtQuick; Item { objectName: 'q'; Component.onDestruction: console.log('gone') }", tc); compare(o.objectName, "q") }
    function test_required() { const o = createTemporaryObject(w, tc); compare(o, null) }
    function test_wait() { const t = Date.now(); wait(50); verify(Date.now() - t >= 49); sleep(20); wait(0) }
    function test_render() { verify(waitForRendering(tc, 200)); verify(waitForPolish(tc, 20)) }
    function test_grab() { const g = grabImage(tc); console.log(g.width, g.height, g.pixel(0, 0), g.red(0, 0), typeof g.equals, typeof g.save, typeof g.size) }
    function test_throwing_wait() { try { tryCompare(tc, "x", 9, 30) } catch (e) { console.log("caught", e.message, e) } console.log("after") }
    function test_later() { let n = 0; Qt.callLater(() => n++); compare(n, 0); wait(0); compare(n, 1) }
    width: 20; height: 10
}
