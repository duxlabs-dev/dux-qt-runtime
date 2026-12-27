import QtQuick

// Other rows of the same model, as a search does.
Count {
    steps: 60
    act: n => {
        rows.clear();
        for (let i = 0; i < 30; i++)
            rows.append({ t: "Row " + (i + n) });
        v.forceLayout();
    }
    ListView {
        id: v
        anchors.fill: parent
        model: ListModel { id: rows }
        delegate: Named {}
    }
}
