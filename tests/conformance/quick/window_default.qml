import QtQuick

Window {
    id: win
    visible: true
    property var input: ["wait 40", "call report"]
    onWidthChanged: console.log("width", width)
    Rectangle { id: r; anchors.fill: parent }
    Window { id: wide; visible: true; width: 90 }
    Window { id: least; visible: true; minimumWidth: 70; minimumHeight: 300 }
    function report() { for (const w of [win, wide, least]) console.log(w.width, w.height, w.contentItem.width, w.contentItem.height); console.log(r.width) }
    Component.onCompleted: report()
}
