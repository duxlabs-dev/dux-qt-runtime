import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Flickable {
        id: area; width: 100; height: 80; contentWidth: 100; contentHeight: 320
        ScrollBar.vertical: ScrollBar { id: bar }
    }
    // It begins where it was put, and its bar goes on with another view.
    ScrollView {
        id: scrolled; x: 100; width: 100; height: 100
        Flickable { contentWidth: 100; contentHeight: 200; contentY: 50 }
    }
    Flickable { id: other; contentWidth: 100; contentHeight: 400 }
    // The view that it made for its content gives way to one that was scrolled before.
    ScrollView { id: made; x: 200; width: 100; height: 100; Item { implicitHeight: 300 } }
    Flickable { id: sized; contentWidth: 100; contentHeight: 400; contentY: 50 }
    // Its rows have margins beside them, which the bar across them shows.
    ListView {
        id: sides; width: 100; height: 20; leftMargin: 60; rightMargin: 60; model: 3
        delegate: Item { width: 60; height: 20 }
        ScrollBar.horizontal: ScrollBar { }
        function tell() { console.log(contentX.toFixed(), ScrollBar.horizontal.size.toFixed(3), ScrollBar.horizontal.position.toFixed(3), visibleArea.xPosition.toFixed(3), atXBeginning, atXEnd) }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(bar.size, bar.position)
            area.contentY = 80
            console.log(bar.position)
            bar.position = 0.5
            console.log(area.contentY)
            const own = scrolled.ScrollBar.vertical
            console.log(scrolled.contentItem.contentY, own.size, own.position)
            scrolled.contentItem = other
            other.contentY = 100
            console.log(own.size, own.position)
            own.position = 0.5
            console.log(other.contentY)
            made.contentItem = sized
            const its = made.ScrollBar.vertical
            console.log(sized.contentHeight, sized.contentY, its.position, its.size)
            for (const x of [-10, -60, 60]) {
                sides.contentX = x
                sides.tell()
            }
            sides.ScrollBar.horizontal.position = 0.1
            sides.tell()
            Qt.quit()
        }
    }
}
