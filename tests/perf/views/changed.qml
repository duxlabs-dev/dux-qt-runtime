import QtQuick

// A few rows go, come and move in a list that is shown.
Count {
    steps: 120
    act: n => {
        rows.remove(n % 7);
        rows.insert(3, { t: "New " + n });
        rows.move(1, 5, 2);
        v.forceLayout();
    }
    ListView {
        id: v
        anchors.fill: parent
        model: ListModel { id: rows }
        delegate: Named {}
        Component.onCompleted: {
            for (let i = 0; i < 1000; i++)
                rows.append({ t: "Row " + i });
        }
    }
}
