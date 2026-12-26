import QtQuick

Item {
    id: root
    component Box: Rectangle {
        border { id: e; width: 3 }
    }
    ListView {
        id: list
        section { id: s; property: "a"; criteria: ViewSection.FirstCharacter }
        model: 1
        delegate: Rectangle { border { id: edge2; width: index + 4 } Component.onCompleted: console.log("delegate", edge2.width, border === edge2) }
    }
    Rectangle { id: r; width: edge.width * 10; border { id: edge; width: 2; color: "red"; onWidthChanged: console.log("width", edge.width) } }
    Item { id: a; anchors { id: anch; fill: parent; margins: edge.width } }
    Box { id: box }
    Connections { target: edge; function onColorChanged() { console.log("color", edge.color) } }
    Binding { target: anch; property: "leftMargin"; value: 9 }
    Component.onCompleted: {
        console.log(s.property, s === list.section);
        console.log(edge.width, r.width, anch.margins, a.anchors.leftMargin);
        edge.width = 5;
        edge.color = "blue";
        console.log(r.width, r.border.width, anch.margins);
        edge.width = 6;
        console.log(r.width, box.border.width);
        console.log(typeof edge2);
        Qt.quit();
    }
    width: 100; height: 100
}
