import QtQuick
import QtTest

Rectangle {
    id: root
    width: 50
    height: 50

    QtObject { id: neither }

    TestCase {
        name: "FrameTargets"
        when: windowShown

        function test_window() {
            root.color = "green";
            verify(waitForRendering(root.Window.window, 2000));
        }

        function test_neither() {
            let message = "";
            try {
                waitForRendering(neither);
            } catch (e) {
                message = String(e);
            }
            compare(message, "TypeError: waitForRendering requires an Item or Window type");
        }
    }
}
