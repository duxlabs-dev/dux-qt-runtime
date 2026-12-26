import QtQuick

Rectangle {
    id: root
    property real source: 4
    property real sample: source + 1
    x: source + 1
    radius: source + 1
    opacity: source / 10
    Behavior on x { id: bx; NumberAnimation {} }
    Behavior on sample { id: bs; NumberAnimation {} }
    Behavior on radius { id: br; NumberAnimation {} }
    Behavior on opacity { id: bo; NumberAnimation {} }
    Component.onCompleted: {
        console.log(x, sample, radius, opacity)
        console.log(bx.targetValue, bs.targetValue, br.targetValue, bo.targetValue)
        Qt.quit()
    }
}
