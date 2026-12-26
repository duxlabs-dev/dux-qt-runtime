import QtQuick

// One component for rows of two models. A role of the second hides a name from further out.
Item {
    id: root
    property int depth: 1
    property string label: "outer"

    ListModel { id: plain }
    ListModel { id: named }
    Component {
        id: part
        Item {
            property string shown: label + depth
            property bool deep: depth > 1
            property int twice: depth * 2
            onTwiceChanged: console.log("twice", twice)
            Component.onCompleted: console.log(kind, shown, deep, twice)
        }
    }
    Repeater { model: plain; delegate: part }
    Repeater { model: named; delegate: part }
    Component.onCompleted: {
        for (let i = 0; i < 6; i++)
            plain.append({ kind: "plain" })
        for (let i = 0; i < 6; i++)
            named.append({ kind: "named", label: "inner" + i, depth: i })
        for (let i = 0; i < 6; i++)
            plain.append({ kind: "plain" })
        depth = 5
        plain.append({ kind: "plain" })
        named.setProperty(0, "depth", 9)
        Qt.quit()
    }
}
