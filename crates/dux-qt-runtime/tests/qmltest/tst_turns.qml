import QtQuick
import QtTest
Item { id: root; width: 30; height: 30; Component { id: c; QtObject { property string n; Component.onDestruction: console.log("gone", n) } }
Timer { id: t; interval: 0; onTriggered: console.log("timer") }
TestCase { name: "Turns"; when: windowShown
function cleanup() { console.log("cleanup") }
function test_a() { Qt.callLater(() => console.log("later a")); t.start() }
function test_b() { createTemporaryObject(c, root, { n: "1" }); createTemporaryObject(c, root, { n: "2" }); Qt.callLater(() => console.log("later b")); t.start() }
function test_c() { console.log("c") }
function test_d() { const o = createTemporaryObject(c, root, { n: "own" }); o.destroy(); console.log("d") }
function test_e() { expectFail("", "why"); fail("x"); console.log("e") }
function test_f() { expectFail("", "why"); try { verify(false) } catch (e) { console.log("caught") } verify(false) }
function test_g() { expectFail("", "why"); skip("s") }
function test_h() { expectFail("", "why"); throw new Error("boom") }
function test_i() { expectFail("", "why"); verify(true); verify(false) }
function test_j() { expectFailContinue("", "why"); console.log(compare(1, 2), verify(true), compare(1, 1)) }
function test_k() { console.log(tryCompare(root, "width", 30), tryVerify(() => true), fuzzyCompare(1, 1, 1), wait(0)) }
function test_l() { expectFail("", "why"); tryCompare(root, "width", 5, 20) }
function test_o() { ignoreWarning() }
function test_p() { failOnWarning("exact"); console.warn("not exact"); console.warn("exact") }
function test_q() { ignoreWarning("a"); ignoreWarning("b"); console.warn("b"); console.error("a") }
function test_r() { failOnWarning(/x/); ignoreWarning("x"); console.warn("x") }
} }
