import QtQuick
import Qt5Compat.GraphicalEffects

Item {
    id: root

    property real amount: 8

    Rectangle {
        id: picture
        width: 100
        height: 60
        visible: false
    }

    DropShadow {
        id: shadow

        source: picture
        anchors.fill: source
        radius: root.amount
        samples: radius * 2 + 1
        verticalOffset: 2
        transparentBorder: true
    }

    GaussianBlur {
        id: blur

        source: picture
        radius: root.amount
        samples: radius * 2 + 1
    }

    Component.onCompleted: {
        for (const n of [0, 6, 8.5, 35, 100]) {
            amount = n;
            console.log(shadow.width, shadow.height, shadow.radius, shadow.samples, blur.radius, blur.samples, blur.deviation.toFixed(5));
        }
        Qt.quit();
    }
}
