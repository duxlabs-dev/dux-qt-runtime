import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    TabBar {
        id: bar; width: 180; height: 40; spacing: 0; padding: 0
        TabButton { id: a }
        TabButton { id: b }
        TabButton { id: c }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(bar.count, bar.currentIndex, a.checked, a.width, b.width)
            b.click()
            console.log(bar.currentIndex, a.checked, b.checked, b.TabBar.index)
            bar.moveItem(1, 2)
            console.log(bar.currentIndex, bar.itemAt(2) === b)
            Qt.quit()
        }
    }
}
