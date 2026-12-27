import QtQuick

// Another array each time, as a binding gives it.
Count {
    steps: 60
    act: n => {
        v.model = Array.from({ length: 30 }, (_, i) => "Row " + (i + n));
        v.forceLayout();
    }
    ListView {
        id: v
        anchors.fill: parent
        delegate: Named {
            required property string modelData
            t: modelData
        }
    }
}
