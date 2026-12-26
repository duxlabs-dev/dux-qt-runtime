import QtQuick

Item {
    id: root
    Item { id: i; property real zz: 3; property var v: [1]; width: 7 }
    Binding { target: i; property: "nope"; value: 3 }
    Binding { target: null; property: "zz"; value: 3 }
    Binding { target: i; property: "v" }
    Binding { target: i; property: "width"; value: "str" }
    Binding { target: i; property: "width.deep"; value: 3 }
    Binding { target: i; property: "childrenRect"; value: 3 }
    Binding { nobody.width: 3 }

    Component.onCompleted: {
        console.log(i.width, i.zz, i.v)
        Qt.quit()
    }
}
