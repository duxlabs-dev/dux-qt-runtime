import QtQuick

// The ids in an object that becomes a component by its property's type aren't names outside of it.
Item {
    id: root

    property bool pill: false
    readonly property real size: pill ? 20 : 8
    readonly property bool both: { return pill && true; }

    function read() {
        return pill;
    }

    Repeater {
        id: repeater
        model: 1
        Item {
            property bool seen: root.pill
            property string own: pill.objectName + " " + inner.item.objectName
            Item { id: pill; objectName: "delegate" }
            Loader {
                id: inner
                sourceComponent: Item {
                    objectName: "deep " + pill.objectName + " " + deep.objectName
                    Item { id: deep; objectName: "deepest" }
                }
            }
        }
    }
    Loader {
        id: loader
        sourceComponent: Item {
            property string text: inside.objectName + " " + typeof pill
            Item { id: inside; objectName: "loaded" }
        }
    }

    Component.onCompleted: {
        pill = true;
        console.log(size, both, read(), typeof inside, typeof deep);
        console.log(repeater.itemAt(0).own, repeater.itemAt(0).seen, loader.item.text);
        Qt.quit();
    }
}
