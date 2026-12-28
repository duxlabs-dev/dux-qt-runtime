import QtQuick

// A timer that is late because the start took longer finds the window with its size.
Window {
    id: win; property int made: 0
    width: 200; height: 400; visible: true
    ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 100; i++) append({ n: i }); const t = Date.now(); while (Date.now() - t < 60); console.log("filled", list.height, win.contentItem.height) } }
    ListView { id: list; anchors.fill: parent; cacheBuffer: 0; model: rows; onHeightChanged: console.log("height", height)
        delegate: Item { width: 200; height: 20; Component.onCompleted: win.made++ } }
    Item { id: plain; anchors.fill: parent }
    Component.onCompleted: console.log("complete", list.height, plain.height, win.contentItem.height)
    Timer { interval: 30; running: true; onTriggered: { console.log("timer", list.height, plain.height, win.contentItem.height, win.height, made); list.contentY += 20; list.forceLayout(); console.log(made, list.count); Qt.quit() } }
}
