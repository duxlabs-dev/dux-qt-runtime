import QtQuick

// Other rows that a frame makes, as in an application, until those of the `cacheBuffer` are there as well.
Count {
    id: root
    steps: 40
    // It waits for all of them itself.
    rest: 1
    view: v
    act: n => {
        waits = true;
        rows.clear();
        for (let i = 0; i < 100; i++)
            rows.append({ t: "Row " + (i + n) });
    }
    Window {
        visible: true
        width: 400
        height: 800
        ListView {
            id: v
            anchors.fill: parent
            model: ListModel { id: rows }
            delegate: Named {
                Component.onCompleted: {
                    if (t == "Row " + (root.step + 28))
                        root.waits = false;
                }
            }
        }
    }
}
