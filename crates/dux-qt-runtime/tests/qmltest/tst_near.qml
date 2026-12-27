import QtQuick
import QtTest
Item { id: root; Item { id: k1 } Item { id: k2 }
property list<int> ints: [1, 2]; property var o: ({ a: 1 }); property font f1: Qt.font({ family: "x", pixelSize: 5 }); property font f2: Qt.font({ family: "x", pixelSize: 5 })
TestCase { name: "Near"
function ok(a, b) { const r = []; r.push(qtest_compareInternal(a, b)); return r[0] }
function test_near() { const out = []; for (const [a, b] of [[1, 1.0001], [1, 1.00001], [1, 1.000001], [1, 1.0000001], [0, 1e-5], [0, 1e-6], [0, 1e-7],[0, 1e-12], [1e6, 1e6 + 1], [1e6, 1e6 + 0.1], [1e6, 1e6 + 0.001], [1e6, 1e6+1e-5], [1e6, 1e6 + 1e-6], [Infinity, Infinity], [Infinity, -Infinity], [0, -0], [1, NaN]]) out.push(ok(a, b)); console.log(out.join(" ")) }
function test_types() { const f = () => 1; console.log(ok(root.ints, [1, 2]), ok(root.children, [k1, k2, this]), ok([k1], [k2]), ok(root.f1, root.f2), ok(Qt.rgba(1,0,0,1), "red"), ok("red", Qt.rgba(1,0,0,1)), ok("#ff0000", Qt.rgba(1,0,0,1)), ok(Qt.size(1,2), Qt.point(1,2)), ok(f, f), ok(Qt.url("file:///a"), "file:///a"), ok("file:///a", Qt.url("file:///a")), ok({ a: undefined }, {}), ok({}, { a: undefined }), ok([1, , 3], [1, undefined, 3]), ok(new Date(NaN), new Date(NaN)), ok(new Date(1), 1), ok(null, null), ok(undefined, undefined), ok("", null), ok(0, false), ok(Qt.rect(0,0,1,1), Qt.rect(0,0,1,1.0000001)), ok(Qt.vector2d(1,2), Qt.vector2d(1,2)), ok(new Error("a"), new Error("a")), ok(new Map([[1, 2]]), new Map([[1, 3]]))) }
} }
