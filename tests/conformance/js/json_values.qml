import QtQuick

Item {
    Component.onCompleted: {
        console.log(JSON.stringify({pt: Qt.point(1,2), color: Qt.rgba(1,0,0,1), rect: Qt.rect(1,2,3,4), date: new Date(0)}))
        Qt.quit()
    }
}
