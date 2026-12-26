import QtQuick
import QtQuick.Controls.Basic

Window {
    width: 240; height: 140; visible: true
    property var input: ["press 190 60", "move 170 60", "move 135 60", "move 40 60", "move 15 60", "release 15 60", "wait 550", "call report"]
    SwipeView {
        id: pages; width: 200; height: 120
        Item {}
        Item { id: second }
    }
    function report() {
        console.log(pages.currentIndex, pages.currentItem === second, second.SwipeView.isCurrentItem)
    }
}
