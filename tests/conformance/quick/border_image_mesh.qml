import QtQuick

Item {
    property bool done: false

    GridMesh { id: g }
    BorderImageMesh {
        id: m
        border { left: 1; top: 2 }
        horizontalTileMode: BorderImageMesh.Repeat
        onSizeChanged: console.log("size", size.width, size.height)
    }

    Component.onCompleted: {
        console.log(m.border.left, m.border.top, m.border.right, m.border.bottom, m.size.width, m.size.height);
        console.log(m.horizontalTileMode, m.verticalTileMode);
        m.size = Qt.size(3, 4);
        console.log(m instanceof ShaderEffectMesh, g instanceof ShaderEffectMesh);
        done = true;
    }
}
