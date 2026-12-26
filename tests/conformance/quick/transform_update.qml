import QtQuick

Item {
    width: 10; height: 10
    transform: [Translate { id: t }, Scale { id: s; onScaleChanged: console.log("scaleChanged") }, Rotation { id: r }, Matrix4x4 { id: m }, Shear { id: h }]
    Component.onCompleted: {
        for (const o of [t, s, r, m, h]) console.log(typeof o.update, o.update());
        s.xScale = 2; s.yScale = 3; s.zScale = 4; s.origin.x = 3;
        Qt.quit();
    }
}
