import QtQuick
import Qt5Compat.GraphicalEffects

Item {
    Rectangle {
        id: picture
        width: 100
        height: 60
        visible: false
    }

    GaussianBlur {
        id: blur
    }

    DropShadow {
        id: shadow
        source: picture
        anchors.fill: picture
    }

    Component.onCompleted: {
        console.log(blur.source, blur.radius, blur.samples, blur.deviation.toFixed(5), blur.transparentBorder, blur.cached);
        console.log(shadow.source === picture, shadow.radius, shadow.samples, shadow.color, shadow.spread, shadow.transparentBorder, shadow.cached);
        console.log(shadow.width, shadow.height, shadow.horizontalOffset, shadow.verticalOffset);
        blur.source = picture;
        blur.samples = 16;
        shadow.samples = 25;
        console.log(blur.source === picture, blur.radius, blur.deviation.toFixed(5), shadow.radius);
        blur.radius = 35;
        blur.samples = 71;
        blur.transparentBorder = true;
        shadow.color = "#44000000";
        shadow.horizontalOffset = -4;
        shadow.verticalOffset = 2;
        console.log(blur.radius, blur.deviation.toFixed(5), blur.transparentBorder);
        console.log(shadow.color, shadow.horizontalOffset, shadow.verticalOffset);
        Qt.quit();
    }
}
