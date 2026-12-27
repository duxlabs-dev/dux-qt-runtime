import QtQuick
import QtTest
Item { id: root; width: 10; height: 10; signal hit(int a); property int n
Item { id: ghost; signal hit(int a) }
SignalSpy { id: one; target: root; signalName: "hit" }
SignalSpy { id: on; target: root; signalName: "onHit" }
SignalSpy { id: late; signalName: "hit" }
Component { id: made; QtObject { signal hit(int a); Component.onDestruction: hit(9) } }
TestCase { name: "Spy2"
function test_a() { root.hit(1); compare(one.count, 1); console.log(on.valid, on.count, root.n, one.signalArguments[0][0], one.signalArguments[0].length, typeof one.signalArguments) }
function test_b_gone() { late.target = made.createObject(null); verify(late.valid); late.target.hit(1); compare(late.count, 1); late.target.destroy(); wait(0); console.log(late.target, late.valid, late.count) }
function test_d_target() { one.target = ghost; console.log(one.count, one.valid); ghost.hit(1); console.log(one.count) }
} }
