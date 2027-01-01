import QtQuick

// What stood for the rows of a model ends with them, the first row first.
Window {
    id: root

    property var kept: []

    function is(o) {
        return o ? "there" : "gone";
    }

    width: 100
    height: 100
    visible: true

    component Holder: QtObject {
        required property string name
        property QtObject row

        onRowChanged: console.log(name, "row", root.is(row))
    }

    Component {
        id: holder

        Holder {}
    }

    Component {
        id: kid

        QtObject {
            required property int n

            Component.onDestruction: console.log("kid of", n, "ends")
        }
    }

    ListModel {
        id: rows
    }

    ListModel {
        id: nested
    }

    QtObject {
        id: lists

        property QtObject first
        property QtObject second

        onFirstChanged: console.log("first", root.is(first), "second", root.is(second))
        onSecondChanged: console.log("second", root.is(second), "first", root.is(first))
    }

    Timer {
        interval: 50
        running: true
        onTriggered: {
            rows.append([{ n: 0 }, { n: 1 }, { n: 2 }, { n: 3 }, { n: 4 }, { n: 5 }, { n: 6 }]);
            // Made in another order than the rows have.
            for (const i of [2, 6, 0, 4, 3, 1, 5]) {
                const row = rows.get(i);
                root.kept.push(i % 3 ? kid.createObject(row, { n: i }) : holder.createObject(root, { name: "holder " + i, row }));
            }
            nested.append([{ parts: [{ v: 1 }] }, { parts: [{ v: 2 }] }]);
            lists.first = nested.get(0).parts;
            lists.second = nested.get(1).parts;
            console.log("two go");
            rows.remove(1, 3);
            later.start();
        }
    }

    Timer {
        id: later

        property int step: 0

        interval: 50
        repeat: true
        onTriggered: {
            if (step === 0) {
                console.log("the rest goes", rows.get(0).n, rows.get(1).n);
                rows.clear();
            } else if (step === 1) {
                console.log("the lists go");
                nested.clear();
            } else {
                Qt.quit();
            }
            step++;
        }
    }
}
