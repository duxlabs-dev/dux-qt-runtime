import QtQuick

// Back to the first row from far below: the current one is there at once, under the label of its section, and where the
// rows began elsewhere. An offset given right after counts from there. Going up row by row keeps rows above ready.
Window {
    id: root

    width: 200
    height: 200
    visible: true

    property var steps: [["", () => sections.positionViewAtEnd()], ["sections beginning", () => sections.positionViewAtBeginning()], ["moved end", () => moved.positionViewAtEnd()], ["moved 30 before, beginning, 1", () => {
        rows.insert(0, Array.from({ length: 30 }, () => ({ v: 1 })));
        moved.currentIndex = 0;
        moved.positionViewAtBeginning();
        moved.contentY = 1;
    }], ["keys end", () => {
        keys.currentIndex = 499;
        keys.positionViewAtEnd();
    }], ["keys up", () => {
        for (let i = 0; i < 12; i++)
            keys.decrementCurrentIndex();
    }]]

    property string told

    function tell(what) {
        const v = what.startsWith("sections") ? sections : what.startsWith("moved") ? moved : keys;
        let first = 1e9;
        for (const c of v.contentItem.children)
            if (c.row > 0 && c.visible)
                first = Math.min(first, c.row);
        console.log(what, "at", Math.round(v.contentY - v.originY), "current", v.currentIndex, Math.round(v.currentItem.y - v.originY), "highlight", Math.round(v.highlightItem.y - v.originY), "first after 0", first);
    }

    ListModel {
        id: rows
    }

    component Cell: Item {
        required property int index
        property int row: index

        width: 50
        height: 20
    }

    component Rows: ListView {
        width: 60
        height: 200
        cacheBuffer: 200
        currentIndex: 0
        highlight: Item {}
        delegate: Cell {}
    }

    Rows {
        id: sections

        model: rows
        section.property: "v"
        section.delegate: Item {
            width: 50
            height: 30
        }
        onContentYChanged: itemAtIndex(0)
    }

    Rows {
        id: moved

        x: 60
        model: rows
    }

    Rows {
        id: keys

        x: 120
        highlightMoveDuration: 0
        model: 500
    }

    Timer {
        interval: 150
        running: true
        repeat: true
        onTriggered: {
            if (root.told)
                root.tell(root.told);
            if (!root.steps.length)
                return Qt.quit();
            const [what, go] = root.steps.shift();
            root.told = what;
            go();
        }
    }

    Component.onCompleted: rows.append(Array.from({ length: 500 }, (_, i) => ({ v: Math.floor(i / 10) })))
}
