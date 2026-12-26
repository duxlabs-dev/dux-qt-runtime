import QtQuick

Window {
    id: win
    width: 200; height: 240; visible: true
    property var input: ["call run"]
    property int selected: 0
    Transition { id: entering; NumberAnimation { properties: "x,y"; duration: 100 } }
    function fill() {
        for (let i = 0; i < 40; ++i)
            rows.append({});
    }
    ListModel { id: rows }
    GridView {
        id: list
        anchors.fill: parent
        model: rows
        cellWidth: 100; cellHeight: 50
        reuseItems: true
        boundsBehavior: Flickable.StopAtBounds
        currentIndex: win.selected
        highlightFollowsCurrentItem: false
        onCurrentIndexChanged: {
            if (currentIndex < 0)
                return;
            positionViewAtIndex(currentIndex, GridView.Contain);
            const row = itemAtIndex(currentIndex);
            console.log("  current", currentIndex, count, [0, 1, 4, 5].map(i => itemAtIndex(i)?.y), currentItem?.y);
            if (row && row.y + row.height > contentY + height)
                contentY = row.y + row.height - height;
        }
        delegate: Rectangle {
            required property int index
            width: 98; height: 48
            GridView.onAdd: if (index === 1) console.log("add", index, y, list.itemAtIndex(4)?.y)
        }
    }
    function report() {
        list.forceLayout();
        console.log(list.count, list.contentY, list.originY, list.currentIndex);
    }
    function run() {
        fill();
        report();
        for (let i = 0; i < 2; ++i) {
            rows.clear();
            report();
            fill();
            report();
        }
        rows.insert(0, [{}, {}]);
        report();
        list.reuseItems = false;
        list.add = entering;
        for (const enabled of [false, true]) {
            rows.clear();
            report();
            entering.enabled = enabled;
            fill();
            report();
        }
    }
}
