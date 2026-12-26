import QtQuick

Item {
    property list<int> entries: [1, 2]
    property int count: entries.length
    onCountChanged: console.log("count", count)

    Component.onCompleted: {
        entries.push(3)
        entries[1] = 9
        entries.pop()
        console.log(count, entries)
        Qt.quit()
    }
}
