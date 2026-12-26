import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["click 10 10", "click 60 10", "click 110 10", "click 160 10", "click 10 60", "click 60 60"]
    component Area: MouseArea { width: 50; height: 50; onClicked: console.log(objectName) }
    Area { objectName: "bottom"; anchors.fill: parent }
    Area { objectName: "raised"; z: 1 }
    Area { objectName: "later"
        Area { objectName: "child below"; z: -1; width: 100 } }
    Area { objectName: "invisible"; x: 100; visible: false }
    Area { objectName: "disabled"; x: 150; enabled: false }
    Area { objectName: "transparent"; y: 50; opacity: 0 }
    Item { x: 50; y: 50; width: 50; height: 50; enabled: false; Area { objectName: "disabled parent" } }
}
