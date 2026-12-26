import QtQuick
Item {
    id: root
    property list<QtObject> all: [
        FontMetrics { objectName: "metrics" }, TextMetrics { objectName: "text" }, FontLoader { objectName: "loader" },
        Translate { objectName: "translate" }, IntValidator { objectName: "validator" }, Timer { objectName: "timer" }, Item { objectName: "item" }
    ]
    property QtObject one: FontMetrics { objectName: "one" }
    property QtObject later
    component Holder: QtObject { default property list<QtObject> data }
    Holder { id: holder; FontMetrics {} Scale {} }
    Component.onCompleted: {
        for (const o of all) { later = o; console.log(o.objectName, later === o, o instanceof QtObject, (o as QtObject) === o); }
        console.log(one.objectName, holder.data.length);
        Qt.quit();
    }
}
