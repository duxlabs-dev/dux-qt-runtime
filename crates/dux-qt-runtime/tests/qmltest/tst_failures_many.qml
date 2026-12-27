import QtTest

TestCase {
    name: "FailuresMany"

    function test_row_data() { return Array.from({ length: 256 }, (_, i) => ({ tag: "row" + i })) }
    function test_row() { fail("no") }
}
