import QtQuick

Item {
    component Badge: Item {
        enum StateCode { Off = 2, On = 4 }
        property int code: Badge.On
    }
    Badge { id: b }

    Component.onCompleted: {
        console.log(Badge.On, Badge.Off, b.code, b.On)
        Qt.quit()
    }
}
