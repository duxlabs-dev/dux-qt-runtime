import QtQuick

// The layout of one item changes three hundred others, which have to be laid out as well.
Window {
    id: outer
    width: 400
    height: 400
    visible: true
    property int gap: 1

    Column {
        id: column
        Repeater {
            model: 300
            Row {
                required property int index
                spacing: outer.gap
                Rectangle { width: 10; height: 2 + parent.index % 3 }
                Rectangle { width: 5; height: 1 }
            }
        }
    }
    Row {
        x: 100
        onWidthChanged: if (width > 25) outer.gap = 3
        Rectangle { width: 10; height: 10 }
        Rectangle { id: second; width: 10; height: 10 }
    }
    Timer { interval: 200; running: true; onTriggered: second.width = 20 }
    Timer {
        interval: 500
        running: true
        onTriggered: {
            let wide = 0;
            for (const row of column.children) {
                if (row.width === 18)
                    wide++;
            }
            console.log(outer.gap, column.width, column.height, wide);
            Qt.quit();
        }
    }
}
