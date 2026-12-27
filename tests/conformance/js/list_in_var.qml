import QtQuick

Item {
    id: root
    property list<QtObject> own: [a, b]
    property var held: own
    property var bound: on ? own : []
    property bool on: true
    QtObject { id: a; objectName: "a" }
    QtObject { id: b; objectName: "b" }
    Item { id: parentOfTwo; Item {} Item {} }
    property var kids: parentOfTwo.children
    Component.onCompleted: {
        held = [];
        console.log(held.length, own.length);
        on = false;
        console.log(bound.length, own.length);
        on = true;
        console.log(bound.length, own.length);
        kids = [a];
        console.log(kids.length, parentOfTwo.children.length);
        held = own;
        held.push(a);
        console.log(held.length, own.length);
        own = [b];
        console.log(own.length, held.length, bound.length);
        Qt.quit();
    }
}
