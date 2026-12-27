import QtQuick
import QtTest
Item { id: root; signal hit
SignalSpy { id: spy; target: root; signalName: "hit" }
SignalSpy { id: spy2; target: root; signalName: "hit" }
Timer { id: t; interval: 20; onTriggered: root.hit() }
TestCase { name: "Fz"
function f(a, b, d) { try { fuzzyCompare(a, b, d); console.log("same") } catch (e) { console.log("differs") } }
function test_a() { f(Qt.rgba(1,0,0,1), Qt.rgba(0.99,0,0,1), 0.005) }
function test_b() { f(Qt.rgba(1,0,0,1), Qt.rgba(0.99,0,0,1), 0.02) }
function test_c() { f(Qt.rgba(1,0,0,1), Qt.rgba(0.99,0,0,1), 2) }
function test_d() { f(Qt.rgba(1,0,0,1), Qt.rgba(0.99,0,0,1), 3) }
function test_e() { f(Qt.rgba(1,0,0,1), "#fe0000", 1) }
function test_f() { f(Qt.rgba(1,0,0,1), "red", 0) }
function test_g() { f("#ff0000", Qt.rgba(1,0,0,1), 0) }
function test_h() { f(Qt.rgba(1,0,0,1), Qt.rgba(1,0,0,0.5), 5) }
function test_i() { root.hit(); root.hit(); spy.wait(20); spy.wait(20); console.log("two"); try { spy.wait(20) } catch (e) { console.log("third failed") } root.hit(); try { spy.wait(20); console.log("ok") } catch (e) { console.log("fourth failed") } }
function test_j() { t.start(); spy2.clear(); spy2.wait(300); console.log(spy2.count); t.start(); spy2.wait(300); console.log(spy2.count) }
} }
