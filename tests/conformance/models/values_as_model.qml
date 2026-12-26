import QtQuick
import QtQml

// What counts as how many rows, and what the property then holds.
Item {
    id: root
    Component.onCompleted: {
        const values = {
            url: Qt.resolvedUrl("red"), text: "red", empty: "", yes: true, no: false, point: Qt.point(1, 2),
            color: Qt.color("red"), half: 2.7, minus: -1, nan: NaN, number: "3", nothing: null, missing: undefined,
            regexp: /a/, object: root
        };
        for (const name in values)
            for (const view of [instances, repeater, list]) {
                view.model = values[name];
                view.forceLayout?.();
                const model = view.model;
                console.log(name, view.count, name === "object" || name === "url" ? typeof model : String(model));
            }
        Qt.quit();
    }
    Instantiator {
        id: instances
        delegate: QtObject {
            required property var modelData
            Component.onCompleted: console.log("  instance", modelData === root ? "root" : JSON.stringify(modelData))
        }
    }
    Repeater {
        id: repeater
        delegate: Item {
            required property var modelData
            Component.onCompleted: console.log("  item", modelData === root ? "root" : JSON.stringify(modelData))
        }
    }
    ListView {
        id: list
        width: 100
        height: 100
        delegate: Item {
            required property var modelData
            height: 10
            Component.onCompleted: console.log("  row", modelData === root ? "root" : JSON.stringify(modelData))
        }
    }
}
