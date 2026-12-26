import QtQuick

Item {
    property var entries: [1, 2]
    property int count: entries.length

    Component.onCompleted: {
        entries.push(3)
        console.log(count, entries.length)
        entries = entries.slice()
        console.log(count)
        Qt.quit()
    }
}
