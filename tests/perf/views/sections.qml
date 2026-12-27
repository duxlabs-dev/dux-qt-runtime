import QtQuick

// Without a window no frame lays the rows out that come after the view is complete.
Count {
    steps: 120
    act: n => v.contentY = n * 35
    ListView {
        id: v
        anchors.fill: parent
        model: ListModel { id: rows }
        section.property: "k"
        section.delegate: Text {
            required property string section
            height: 20
            text: section
        }
        delegate: Entry {}
        Component.onCompleted: {
            for (let i = 0; i < 1500; i++)
                rows.append({ k: "s" + Math.floor(i / 7) });
            v.forceLayout();
        }
    }
}
