import QtQuick

Item {
    TextInput {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "abc"
        cursorDelegate: Rectangle {
            objectName: "cursor"
            width: 3
            color: "red"
            visible: t.cursorVisible
            Component.onCompleted: console.log("made", parent === t, height)
            Component.onDestruction: console.log("gone")
        }
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        const find = () => t.children.length ? Array.from(t.children).filter(c => c.objectName === "cursor")[0] : undefined;
        const show = () => { const c = find(); console.log(c ? [r(c.x), r(c.y), r(c.width), r(c.height), c.visible].join(" ") : "none"); };
        show();
        t.cursorPosition = 2;
        show();
        t.cursorVisible = true;
        show();
        t.font.pixelSize = 20;
        show();
        t.readOnly = true;
        show();
        t.cursorDelegate = null;
        show();
        Qt.quit();
    }
}
