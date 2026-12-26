import QtQuick

Item {
    property int base: 1
    property int twice: base * 2
    property int total: twice + 3
    onBaseChanged: console.log("base", base, twice, total)
    onTwiceChanged: console.log("twice", base, twice, total)
    onTotalChanged: console.log("total", base, twice, total)

    Component.onCompleted: {
        base = 5
        console.log("final", total)
        Qt.quit()
    }
}
