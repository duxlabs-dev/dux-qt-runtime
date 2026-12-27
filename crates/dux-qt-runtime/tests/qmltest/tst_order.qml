import QtQuick
import QtTest

Item {
    width: 50; height: 60
    TestCase {
        name: "Order"
        function initTestCase() { console.log("initTestCase", running, completed, windowShown, qtest_results === undefined) }
        function cleanupTestCase() { console.log("cleanupTestCase") }
        function init() { console.log("init") }
        function cleanup() { console.log("cleanup") }
        function init_data() { return [{ tag: "g1", g: 1 }, { tag: "g2", g: 2 }] }
        function test_one() { console.log("one") }
        function test_two_data() { return [{ tag: "a", v: 1 }, { tag: "b", v: 2 }, { v: 3 }] }
        function test_two(row) { console.log("two", row.tag, row.v); compare(row.v, 1) }
        function test_none_data() { return [] }
        function test_none() { console.log("never") }
        function test_failInit() {}
    }
    TestCase { name: "Second"; when: windowShown; function test_x() { console.log("size", parent.width, parent.height, Window.window !== null) } }
    TestCase { function test_noname() {} }
    TestCase { name: "InitFails"; function init() { verify(false, "in init") } function cleanup() { console.log("cleanup anyway") } function test_a() { console.log("ran") } function test_b() {} }
    TestCase { name: "InitCaseFails"; function initTestCase() { fail("case") } function test_a() { console.log("ran") } function cleanupTestCase() { console.log("cleaned") } }
    TestCase { name: "CleanupFails"; function cleanup() { fail("in cleanup") } function test_a() { console.log("ran") } }
    TestCase { name: "InitSkips"; function initTestCase() { skip("all") } function test_a() { console.log("ran") } }
}
