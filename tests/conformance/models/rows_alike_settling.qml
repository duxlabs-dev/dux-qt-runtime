import QtQuick

// Bindings read others of the same row that wait for their turn, some with a handler that changes more.
Item {
    id: root
    property int base: 2
    property int log: 0

    ListModel { id: rows }
    Repeater {
        model: rows
        Item {
            id: row
            required property int index
            property int first: second + third
            property int second: { root.log; return third * 2 }
            property int third: root.base
            property int late: early > 3 ? first : -first
            property int early: 1
            property alias inner: child.width
            property bool tall: inner > 10
            readonly property bool here: child !== null && root.base < 4
            onSecondChanged: if (index > 6) early = 4
            onLateChanged: console.log(index, "late", late)
            onThirdChanged: console.log(index, "third", third, second)
            Item { id: child; width: row.first * 2; height: row.tall ? 1 : 2 }
            Component.onCompleted: console.log(index, first, second, third, late, early, inner, tall, here, child.height)
        }
    }
    Component.onCompleted: {
        for (let i = 0; i < 10; i++)
            rows.append({ n: i })
        root.base = 1
        for (let i = 0; i < 3; i++)
            rows.append({ n: i })
        rows.remove(0, 11)
        root.base = 4
        rows.append({ n: 0 })
        Qt.quit()
    }
}
