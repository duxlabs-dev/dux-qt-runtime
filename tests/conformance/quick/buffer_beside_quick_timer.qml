import QtQuick

// The rows of the cacheBuffer come also while a timer never rests.
Window {
    id: w
    visible: true; width: 200; height: 200
    property int made
    property int ticks
    ListView {
        id: v
        anchors.fill: parent
        model: ListModel { id: rows }
        cacheBuffer: 80
        delegate: Item {
            required property string t
            width: 200; height: 20
            Component.onCompleted: w.made++
        }
    }
    function fill() {
        rows.clear();
        for (let i = 0; i < 100; i++)
            rows.append({ t: "Row " + i });
    }
    Timer { interval: 1; running: true; repeat: true; onTriggered: w.ticks++ }
    Timer {
        interval: 700; running: true; repeat: true
        property int n
        onTriggered: {
            console.log(w.made, v.itemAtIndex(9) !== null, v.itemAtIndex(13) !== null, v.itemAtIndex(20) !== null);
            if (++n == 3)
                Qt.quit();
            w.fill();
        }
    }
    Component.onCompleted: fill()
}
