import QtQml

QtObject {
    id: root
    property int amount: 4
    property int doubled: amount * 2
    property int watched: amount + 1
    property string log: ""
    property var calls: ({ count: 0 })
    property int effect: bump()
    property bool ready: false
    onWatchedChanged: if (ready) log += "watch" + watched + " "
    onAmountChanged: if (ready) log += "old" + doubled + " "
    function bump() { return ++calls.count }
    function note() { log += "late" + doubled + " " }
    Component.onCompleted: {
        ready = true
        doubledChanged.connect(note)
        amount = 7
        log += "end" + doubled + " calls" + calls.count
    }
}
