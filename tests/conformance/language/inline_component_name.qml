import QtQuick

QtObject {
    id: root
    component Plain: Item {}
    component Mine: Item { property int n: 3 }
    component Deeper: Mine { property int m: 3 }
    property var made: [plain.createObject(), mine.createObject(), more.createObject(), deeper.createObject(), mine.createObject()]
    property Component plain: Component { Plain {} }
    property Component mine: Component { Mine {} }
    property Component more: Component { Mine { property int o: 1 } }
    property Component deeper: Component { Deeper { objectName: "d" } }
    Component.onCompleted: {
        for (const o of made)
            console.log(String(o).replace(/0x[0-9a-f]+/, "0x").replace(/_\d+/, "_N"))
        Qt.quit()
    }
}
