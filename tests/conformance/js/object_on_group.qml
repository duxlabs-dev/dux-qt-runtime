import QtQuick

// An object that only a name added to a group leads to stays until that lets go of it.
Item {
    id: root
    property int ended: 0
    property var steps: []
    Component { id: part; Item { property Item child: Item { } Component.onDestruction: root.ended++ } }

    function collect() {
        for (let i = 0; i < 20000; i++)
            ({ i: [i] });
        gc();
    }
    function next() {
        const step = steps.shift();
        if (!step) {
            Qt.quit();
            return;
        }
        step();
        collect();
        Qt.callLater(() => { collect(); Qt.callLater(next) });
    }
    Component.onCompleted: {
        steps = [
            () => { for (let i = 0; i < 5; i++) root.anchors["saved" + i] = part.createObject(null) },
            () => { },
            () => {
                console.log("saved", ended, [0, 1, 2, 3, 4].map(i => root.anchors["saved" + i].child !== null));
                for (let i = 0; i < 5; i++) root.anchors["saved" + i] = null;
            },
            () => { },
            () => console.log("let go", ended)
        ];
        next();
    }
}
