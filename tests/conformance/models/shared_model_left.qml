// A view that got another model hears nothing more of the DelegateModel or ObjectModel it had.
import QtQuick
import QtQml.Models
Item {
    id: root
    width: 200
    height: 200
    property bool loud: false
    function tell(...what) {
        if (loud)
            console.log(...what);
    }
    component Rows: DelegateModel {
        property alias list: rows
        model: ListModel { id: rows; ListElement { n: 1 } ListElement { n: 2 } }
        delegate: Item { width: 10; height: 10 }
    }
    component Objects: ObjectModel {
        Item { width: 10; height: 10 }
        Item { width: 10; height: 10 }
    }
    component Views: Item {
        id: views
        property var models
        property Component spare: Item { width: 10; height: 10 }
        readonly property list<QtObject> all: [repeater, instantiator, list, path]
        anchors.fill: parent
        Repeater {
            id: repeater
            model: views.models[0]
            onItemAdded: index => root.tell("repeater added", index)
            onItemRemoved: index => root.tell("repeater removed", index)
            onCountChanged: root.tell("repeater count", count)
        }
        Instantiator {
            id: instantiator
            model: views.models[1]
            onObjectAdded: index => root.tell("instantiator added", index)
            onObjectRemoved: index => root.tell("instantiator removed", index)
            onCountChanged: root.tell("instantiator count", count)
        }
        ListView {
            id: list
            anchors.fill: parent
            model: views.models[2]
            onCurrentIndexChanged: root.tell("list index", currentIndex)
            onCountChanged: root.tell("list count", count)
        }
        PathView {
            id: path
            anchors.fill: parent
            model: views.models[3]
            path: Path { startX: 0; startY: 0; PathLine { x: 100; y: 0 } }
            onCurrentIndexChanged: root.tell("path index", currentIndex)
            onOffsetChanged: root.tell("path offset", offset)
            onCountChanged: root.tell("path count", count)
        }
        function show(when) {
            list.forceLayout();
            console.log(when, repeater.count, instantiator.count, list.count, path.count, "index", list.currentIndex, path.currentIndex, path.offset);
            console.log(" items", repeater.itemAt(1) !== null, repeater.itemAt(0) !== repeater.itemAt(1), repeater.itemAt(2) === null,
                instantiator.objectAt(1) !== null, instantiator.objectAt(2) === null);
        }
        function leave(change) {
            for (const view of all) {
                view.model = 2;
                view.delegate = spare;
            }
            list.currentIndex = 1;
            show("left");
            root.loud = true;
            models.forEach(change);
            root.loud = false;
            show("changed");
        }
    }
    Component { id: rows; Rows {} }
    Component { id: objects; Objects {} }
    Component { id: views; Views {} }
    function check(name, kind, change) {
        console.log("--", name);
        const models = [0, 1, 2, 3].map(() => kind.createObject(root));
        views.createObject(root, { models }).leave(change);
    }
    Component.onCompleted: {
        check("inserted", rows, model => { model.list.insert(0, { n: 3 }); model.list.append({ n: 4 }) });
        check("removed", rows, model => model.list.remove(0));
        check("cleared", rows, model => model.list.clear());
        check("moved", rows, model => model.list.move(0, 1, 1));
        check("objects removed", objects, model => model.remove(0));
        check("objects added", objects, model => model.append(Qt.createQmlObject("import QtQuick; Item {}", root)));
        Qt.quit();
    }
}
