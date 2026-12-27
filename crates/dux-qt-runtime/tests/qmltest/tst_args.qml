import QtQuick
import QtTest
Item { TestCase { name: "One"; function test_a() {} function test_b_data() { return [{tag: "x"}, {tag: "y"}] } function test_b() {} } TestCase { name: "Two"; function test_a() {} } }
