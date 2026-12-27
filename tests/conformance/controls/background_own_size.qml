import QtQuick
import QtQuick.Controls

// A background with a place or a size of its own keeps both along that axis, until an inset is set there.
Item {
    id: root
    width: 300; height: 200

    Slider { id: placed; width: 180; height: 26
        background: Rectangle { x: 6; y: 11; implicitWidth: 200; implicitHeight: 4; width: 168; height: implicitHeight } }
    Slider { id: bound; width: 180; height: 26
        background: Rectangle { x: bound.leftPadding; y: 11; implicitHeight: 4; width: bound.availableWidth; height: 4 } }
    Button { id: button; width: 180; height: 26; leftPadding: 7
        background: Rectangle { x: button.leftPadding; y: 11; implicitHeight: 4; width: button.availableWidth; height: implicitHeight } }
    Button { id: plain; width: 180; height: 26
        background: Rectangle { implicitHeight: 4 } }
    Button { id: sized; width: 180; height: 26
        background: Rectangle { width: 50 } }
    Button { id: inset; width: 180; height: 26; leftInset: 3
        background: Rectangle { x: 9; width: 50; height: 5 } }
    Button { id: later; width: 180; height: 26
        background: Rectangle { x: 9; width: 50; height: 5 } }

    readonly property var all: [placed, bound, button, plain, sized, inset, later]
    function tell(): void {
        console.log(all.map(c => [c.background.x, c.background.y, c.background.width, c.background.height].join(" ")).join(" | "))
    }
    Timer {
        interval: 20; running: true
        onTriggered: {
            root.tell()
            for (const c of root.all) c.width = 120
            root.tell()
            later.topInset = 2; later.rightInset = 4; plain.background.width = 40
            root.tell()
            for (const c of root.all) { c.width = 150; c.height = 30 }
            root.tell()
            Qt.quit()
        }
    }
}
