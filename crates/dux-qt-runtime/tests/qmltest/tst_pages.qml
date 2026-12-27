import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
import QtTest
Item {
    id: win
    width: 400; height: 300
    property string log
    function say(...a) { log += a.join(" ") + "; " }
    MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onPressed: e => win.say("under", e.button) }
    PageIndicator { id: pages; y: 0; count: 4; interactive: true; onCurrentIndexChanged: win.say("index", currentIndex) }
    PageIndicator { id: wide; y: 40; width: 200; height: 40; count: 4; interactive: true; onCurrentIndexChanged: win.say("index", currentIndex) }
    T.PageIndicator { id: templ; y: 90; width: 100; height: 20; count: 3; interactive: true; onCurrentIndexChanged: win.say("index", currentIndex)
        delegate: Rectangle { required property int index; implicitWidth: 20; implicitHeight: 20; color: "blue" }
        contentItem: Row { spacing: 10; Repeater { model: templ.count; delegate: templ.delegate } } }
    MouseArea { id: held; x: 220; width: 50; height: 50; HoverHandler {} onPressed: e => win.say("pressed", e.button, e.buttons); onClicked: e => win.say("clicked", e.button); onPressedButtonsChanged: win.say("buttons", pressedButtons) }
    MouseArea { id: held2; x: 220; y: 60; width: 50; height: 50; acceptedButtons: Qt.NoButton; TapHandler { } onPressed: e => win.say("pressed", e.button); onClicked: e => win.say("clicked", e.button) }
    MouseArea { id: held3; x: 220; y: 120; width: 50; height: 50; acceptedButtons: Qt.NoButton; HoverHandler { id: hover } onPressed: e => win.say("pressed", e.button); onClicked: e => win.say("clicked", e.button); onAcceptedButtonsChanged: win.say("accepts", acceptedButtons) }
    Rectangle { id: plain; x: 280; width: 50; height: 50; HoverHandler { } }
    Button { id: button; x: 280; y: 60; text: "abc"; contentItem.opacity: 0.5; background.visible: false }
    CheckBox { id: check; x: 280; y: 100; indicator.x: 7 }
    Slider { id: slider; x: 280; y: 140; width: 100; handle.opacity: 0.3 }
    TestCase {
        name: "Pages"; when: windowShown
        function take(w) { console.log(w, "|", win.log); win.log = "" }
        function test_pages() {
            console.log(pages.width, pages.height, wide.contentItem.x, wide.contentItem.y, wide.contentItem.width, wide.contentItem.height)
            for (const o of [pages, wide, templ]) for (const x of [2, 8, 15, 18, 22, 28, 34, 40, 48, 55, 80, 95]) if (x < o.width) { mousePress(o, x, 10); const a = win.log; win.log = ""; mouseRelease(o, x, 10); console.log(x, a, "|", win.log); win.log = "" }
            mousePress(pages, 10, 10, Qt.RightButton); mouseRelease(pages, 10, 10, Qt.RightButton); take("right")
            mousePress(pages, 10, 10); mouseMove(pages, 40, 10); take("move"); mouseRelease(pages, 40, 10); take("release")
        }
        function test_held() {
            for (const o of [held, held2, held3]) for (const b of [Qt.LeftButton, Qt.RightButton, Qt.MiddleButton]) { mouseClick(o, 10, 10, b); take(b) }
            console.log(held.acceptedButtons, held2.acceptedButtons, held3.acceptedButtons)
            held3.acceptedButtons = Qt.RightButton; take("set"); console.log(held3.acceptedButtons)
            mouseClick(held3, 10, 10, Qt.LeftButton); take("left")
            mouseClick(plain, 10, 10, Qt.LeftButton); take("plain")
            held3.acceptedButtons = Qt.LeftButton; hover.destroy(); wait(0); console.log(held3.acceptedButtons); mouseClick(held3, 10, 10, Qt.RightButton); take("without")
        }
        function test_parts() { console.log(button.contentItem.opacity, button.background.visible, check.indicator.x, slider.handle.opacity) }
    }
}
