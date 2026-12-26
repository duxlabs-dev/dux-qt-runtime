import QtQuick

Item {
    property int a
    property real b
    property bool c
    property string d
    property var e
    property QtObject f

    Component.onCompleted: {
        console.log(a, b, c, JSON.stringify(d), typeof e, f)
        Qt.quit()
    }
}
