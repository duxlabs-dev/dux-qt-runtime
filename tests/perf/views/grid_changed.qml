import QtQuick

// The same as `changed`, in a grid.
Count {
    steps: 120
    act: n => {
        rows.remove(n % 7);
        rows.insert(3, { t: "New " + n });
        rows.move(1, 5, 2);
        v.forceLayout();
    }
    GridView {
        id: v
        anchors.fill: parent
        cellWidth: 100
        cellHeight: 60
        model: ListModel { id: rows }
        delegate: Named {}
        Component.onCompleted: {
            for (let i = 0; i < 1000; i++)
                rows.append({ t: "Row " + i });
        }
    }
}
