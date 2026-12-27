import QtQuick

Window {
    id: win
    visible: true; width: 100; height: 100
    property quaternion q
    property vector2d v
    property matrix4x4 m
    signal tapped(point: eventPoint)
    onTapped: point => console.log("tapped", point.id >= 0, point.position.x)

    property var input: ["click 15 10"]
    function turn(p: eventPoint, v: vector2d): quaternion { return Qt.quaternion(1, v.x, v.y, 4); }

    TapHandler { id: t; onTapped: point => win.tapped(point) }

    Component.onCompleted: {
        console.log(q, v, m);
        console.log(turn(t.point, Qt.vector2d(2, 3)));
        console.log(InputMethod.visible, InputMethod.animating);
    }
}
