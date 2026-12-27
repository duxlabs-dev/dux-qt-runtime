import QtQuick
import QtTest

Item {
    width: 20
    height: 20

    TestCase {
        name: "InitDataThrows"
        function init_data() { console.log("asked for data"); nope() }
        function init() { console.log("init") }
        function test_a() { console.log("a ran") }
        function test_b_data() { return [{ tag: "own" }] }
        function test_b() { console.log("b ran") }
        function test_c() { console.log("c ran") }
    }
    TestCase {
        name: "InitDataFails"
        function init_data() { verify(false, "bad") }
        function test_a() { console.log("a ran") }
    }
    TestCase {
        name: "InitDataSkips"
        function init_data() { skip("no data today") }
        function test_a() { console.log("a ran") }
        function test_b_data() { return [{ tag: "own" }] }
        function test_b() { console.log("b ran") }
    }
    TestCase {
        name: "InitDataIsNew"
        property int times: 0
        function init_data() { return [{ tag: "row", v: ++times }] }
        function test_a(row) { console.log(row.v); row.v = 9 }
        function test_b(row) { console.log(row.v) }
    }
    TestCase {
        name: "InitDataEmpty"
        function init_data() { return [] }
        function test_a(row) { console.log("a ran", row) }
    }
    TestCase {
        name: "OwnDataSkips"
        function init_data() { return [{ tag: "shared" }] }
        function test_a_data() { skip("not here") }
        function test_a() { console.log("a ran") }
        function test_b(row) { console.log("b ran", row.tag) }
    }
}
