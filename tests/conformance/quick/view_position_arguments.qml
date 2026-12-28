import QtQuick

Item {
    width: 100
    height: 100
    ListView { id: list; width: 100; height: 50; model: 20; delegate: Item { width: 9; height: 10 } }
    GridView { id: grid; width: 100; height: 50; model: 90; cellWidth: 20; cellHeight: 20; delegate: Item { width: 9; height: 10 } }
    Timer {
        interval: 40
        running: true
        onTriggered: {
            for (let v of [list, grid])
                for (let a of [[9, 77], [9, -1], [9, 0], [-4, 0], [9], []]) {
                    v.contentY = 0
                    try { v.positionViewAtIndex(...a) } catch (e) { console.log(e) }
                    console.log(a, v.contentY)
                }
            Qt.quit()
        }
    }
}
