import QtQuick
import QtTest
Item {
    id: root
    width: 200; height: 200
    property string seen
    function at(what, m) { seen += what + "(" + [m.x, m.y, m.button, m.buttons, m.modifiers].join(" ") + ") " }
    MouseArea {
        id: area; x: 20; y: 30; width: 100; height: 80; hoverEnabled: true; acceptedButtons: Qt.AllButtons
        onPressed: m => root.at("press", m)
        onReleased: m => root.at("release", m)
        onClicked: m => root.at("click", m)
        onDoubleClicked: m => root.at("double", m)
        onPositionChanged: m => root.at("move", m)
        onEntered: root.seen += "enter "
        onExited: root.seen += "exit "
        onWheel: w => root.seen += "wheel(" + [w.x, w.y, w.angleDelta, w.pixelDelta, w.buttons, w.modifiers, w.inverted].join(" ") + ") "
    }
    Timer { id: timer; interval: 0; onTriggered: root.seen += "timer " }
    Rectangle { id: turned; x: 150; y: 150; width: 20; height: 20; scale: 2; rotation: 90; MouseArea { anchors.fill: parent; onPressed: m => root.at("turned", m) } }
    TestCase {
        id: tc
        name: "Mouse"; when: windowShown
        function init() { mouseMove(root, 190, 5); root.seen = "" }
        function show() { console.log(root.seen); root.seen = "" }
        function test_a_click() { mouseClick(area); show(); mouseClick(area, 10, 12, Qt.RightButton, Qt.ShiftModifier); show(); mouseClick(area, 1, 1); mouseClick(area, 1, 1); show() }
        function test_b_later() { mouseMove(area, 2, 2); mouseMove(root, 190, 5); root.seen = ""; area.hoverEnabled = false; Qt.callLater(() => root.seen += "later "); timer.start(); mousePress(area, 5, 5); root.seen += "| "; mouseRelease(area, 5, 5); show(); wait(0); show(); area.hoverEnabled = true }
        function test_c_move() { mouseMove(area, 1, 1); root.seen = ""; mouseMove(area, 3, 4); mouseMove(area, 5.5, 6.25); show(); mouseMove(area, 7, 7, -1, Qt.LeftButton); show(); mouseMove(area); show() }
        function test_d_drag() { mouseDrag(area, 10, 10, 30, 0); show(); mouseDrag(area, 10, 10, 40, 60, Qt.LeftButton, Qt.ControlModifier); show(); mouseDrag(area, 10, 10, 2, 1); show(); mouseDrag(area, 10, 10, -5, 13); show() }
        function test_g_turned() { mouseClick(turned, 2, 5); show() }
        function test_i_outside() { mouseClick(area, -5, -5); mouseClick(area, 500, 500); show() }
        function test_l_delay() { const t = Date.now(); mousePress(area, 1, 1, Qt.LeftButton, Qt.NoModifier, 60); const d = Date.now() - t; mouseRelease(area, 1, 1); console.log(d >= 58, d < 200) }
    }
}
