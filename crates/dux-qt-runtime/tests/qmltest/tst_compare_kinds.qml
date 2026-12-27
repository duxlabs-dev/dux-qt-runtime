import QtQuick
import QtTest

TestCase {
    name: "CompareKinds"

    function test_vector3d() {
        const v = Qt.vector3d(1, 2, 3);
        console.log(qtest_compareInternal(v, Qt.vector3d(1, 2, 3.000002)), qtest_compareInternal(v, Qt.vector3d(1, 2, 3.1)));
    }

    function test_exec() {
        const exec = () => null;
        console.log(qtest_compareInternal({ exec, a: 1 }, { exec, a: 2 }), qtest_compareInternal({ exec, a: 1 }, { exec, a: 1 }));
        console.log(qtest_compareInternal(/a/, /a/), qtest_compareInternal(/a/, /b/), qtest_compareInternal(/a/, /a/g));
    }
}
