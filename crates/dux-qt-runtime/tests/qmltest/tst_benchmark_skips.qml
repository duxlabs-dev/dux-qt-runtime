import QtTest

TestCase {
    name: "BenchmarkSkips"

    function init() { skip("not today") }
    function cleanup() { console.log("cleaned up") }
    function benchmark_a() { console.log("ran") }
    function benchmark_once_b() { console.log("ran once") }
}
