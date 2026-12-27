import QtQuick
import QtTest

TestCase {
    name: "InitSkips"

    function init() { skip("not today") }
    function cleanup() { console.log("cleaned up") }
    function test_a() { console.log("ran") }
}
