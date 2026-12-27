import QtQuick
import QtTest

Item {
    id: root
    width: 100
    height: 100

    MultiPointTouchArea {
        anchors.fill: parent
        onPressed: points => console.log("first got", points[0].x, points[0].y)
    }

    Window {
        id: second
        width: 100
        height: 100
        visible: true

        MultiPointTouchArea {
            id: inSecond
            anchors.fill: parent
            onPressed: points => console.log("second got", points[0].x, points[0].y)
        }
    }

    TestCase {
        name: "TouchWindows"
        when: windowShown

        function touch(item, active) {
            active.requestActivate();
            tryVerify(() => active.active);
            const sequence = touchEvent(item);
            sequence.press(1, item, 50, 60).commit();
            sequence.release(1, item, 50, 60).commit();
        }

        function test_keyboard_elsewhere() { touch(root, second) }
        function test_keyboard_here() { touch(inSecond, second) }
    }
}
