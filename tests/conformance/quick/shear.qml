import QtQuick

Item {
    id: root
    property bool done: false

    Item {
        id: i
        width: 40
        height: 40
        transform: Shear {
            id: s
            onXFactorChanged: console.log("xFactor")
            onYFactorChanged: console.log("yFactor")
            onXAngleChanged: console.log("xAngle")
            onYAngleChanged: console.log("yAngle")
            onOriginChanged: console.log("origin")
        }
    }

    function show(n) {
        const p = i.mapToItem(root, 10, 20);
        console.log(n, p.x.toFixed(2), p.y.toFixed(2));
    }

    Component.onCompleted: {
        show("plain");
        s.xFactor = 0.5;
        show("x factor");
        s.yFactor = 0.25;
        show("y factor");
        s.origin = Qt.vector3d(5, 5, 0);
        show("origin");
        s.xAngle = 45;
        show("x angle");
        s.xFactor = 0;
        s.yAngle = -30;
        show("y angle");
        done = true;
    }
}
