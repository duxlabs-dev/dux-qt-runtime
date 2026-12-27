import QtQuick
import QtTest
Item { width: 10; height: 10
TestCase { name: "CleanupCase"; function cleanupTestCase() { fail("end") } function test_a() {} }
TestCase { name: "InitThrows"; function initTestCase() { nope() } function test_a() {} }
TestCase { name: "InitDataBad"; function init_data() { return [] } function test_a() {} }
TestCase { name: "SkipInInit"; function init() { skip("init says") } function test_a() { console.log("ran") } }
TestCase { name: "Weird/name"; function test_a() { compare(1, 2) } }
TestCase { name: "Own"; function test_warn_binding() { console.warn("%s and %1", 5) } function test_warn_ref() { Qt.callLater(() => { nope }); wait(1) } function test_qtype() { fail(5) } function test_nl() { fail("a\nb") } function test_long_wait() { wait(5); return 7 } }
}
