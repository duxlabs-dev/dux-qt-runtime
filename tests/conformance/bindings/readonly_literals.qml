import QtQuick

// A `readonly` property with a literal never changes, but it can be read before it is there, and it has a signal.
Item {
    id: root
    property var log: []
    property string early: [late.flag, late.count, late.text, late.any, late.inner.deep].join()
    property int through: late.named * 2
    component Base: QtObject {
        readonly property int count: 4
        readonly property string text: "t"
        property alias named: inner.deep
        property QtObject inner: QtObject { id: inner; readonly property real deep: 1.5 }
        onCountChanged: root.log.push("count " + count)
    }
    Base {
        id: late
        readonly property bool flag: true
        readonly property var any: null
        readonly property color tint: "red"
        onFlagChanged: root.log.push("flag " + flag)
        onTintChanged: root.log.push("tint " + tint)
        onAnyChanged: root.log.push("any " + any)
    }
    Repeater {
        model: 2
        Item { required property int index; readonly property bool row: true; visible: index < 1 || !late.flag }
    }
    Text { id: shown; visible: late.flag; text: late.text + late.count }
    StateGroup {
        id: group
        states: State { name: "on"; PropertyChanges { target: late; count: shown.x + 7 } PropertyChanges { target: late; flag: false } }
    }
    QtObject { id: list; readonly property list<QtObject> all: [late]; readonly property alias ends: list.end; property int end: 1 }
    StateGroup { id: lists; states: State { name: "on"; PropertyChanges { target: list; all: [late, list]; ends: 9 } } }
    NumberAnimation { id: move; target: late; properties: "named,count"; to: 9; duration: 0 }
    Connections { target: late; function onCountChanged() { root.log.push("heard") } }
    Component.onCompleted: {
        console.log(early, through, shown.text, shown.visible)
        console.log(log.join("; "))
        for (const name of ["flag", "count", "text", "any"])
            try { late[name] = 3 } catch (e) { console.log(e.message) }
        late.countChanged()
        console.log(log.join("; "))
        group.state = "on"
        console.log(late.count, late.flag)
        shown.x = 1
        group.state = ""
        console.log(late.count, late.flag)
        lists.state = "on"
        move.start()
        console.log(list.all.length, list.end, late.count, shown.text)
        console.log(Object.keys(late).join())
        console.log(children.filter(c => c.row && c.visible).length)
        Qt.quit()
    }
}
