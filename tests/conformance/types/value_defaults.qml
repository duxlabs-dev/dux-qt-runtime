import QtQuick

Item {
    property color a
    property point b
    property size c
    property rect d
    property vector3d e
    property quaternion f
    property matrix4x4 g

    Component.onCompleted: {
        console.log(a,b,c,d,e,f,g)
        Qt.quit()
    }
}
