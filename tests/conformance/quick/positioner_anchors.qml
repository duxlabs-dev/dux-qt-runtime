import QtQuick

// A positioner stops at the first child with anchors that are its own to decide.
Item {
    id: root
    width: 300
    height: 100

    readonly property var lines: ({
        "Row": ["left", "right", "horizontalCenter", "top", "bottom", "verticalCenter", "baseline"],
        "Column": ["left", "right", "horizontalCenter", "top", "bottom", "verticalCenter", "baseline"],
        "Flow": ["left", "verticalCenter"],
        "Grid": ["right", "top"]
    })

    function make(kind, anchors) {
        const text = `import QtQuick; ${kind} { width: 90; height: 40; Rectangle { width: 10; height: 10; ${anchors} } Rectangle { width: 5; height: 5 } }`;
        return Qt.createQmlObject(text, root, "made");
    }

    Component.onCompleted: {
        for (const kind in lines) {
            const all = lines[kind].map(l => `anchors.${l}: parent.${l}`);
            all.push("anchors.fill: parent", "anchors.centerIn: parent", "anchors.leftMargin: 3", "visible: false; anchors.fill: parent");
            for (const anchors of all) {
                const o = make(kind, anchors);
                console.log(kind, anchors);
                o.forceLayout();
                console.log(o.children[0].x, o.children[0].y, o.children[1].x, o.children[1].y, o.implicitWidth, o.implicitHeight);
                o.destroy();
            }
        }
        Qt.quit();
    }
}
