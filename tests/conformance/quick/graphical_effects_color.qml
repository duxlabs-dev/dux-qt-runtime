import QtQuick
import Qt5Compat.GraphicalEffects

Item {
    Rectangle {
        id: picture
        width: 90
        height: 60
    }

    Desaturate {
        id: saturation
    }

    RadialGradient {
        id: fill
        width: 140
        height: 80
    }

    RadialGradient {
        id: ripple
        source: picture
        anchors.fill: picture
        gradient: Gradient {
            GradientStop { position: 0; color: "#f08020" }
            GradientStop { position: 0.3; color: "#f08020" }
            GradientStop { position: 0.5; color: "#00f08020" }
        }
    }

    Component.onCompleted: {
        console.log(saturation.source, saturation.desaturation, saturation.cached);
        saturation.source = picture;
        saturation.desaturation = 0.6;
        console.log(saturation.source === picture, saturation.desaturation);
        console.log(fill.source, fill.angle, fill.cached, fill.horizontalOffset, fill.verticalOffset);
        console.log(fill.horizontalRadius, fill.verticalRadius, fill.gradient.stops[0].color, fill.gradient.stops[1].color);
        picture.width = 120;
        console.log(ripple.source === picture, ripple.horizontalRadius, ripple.verticalRadius, ripple.gradient.stops.length);
        for (const stop of ripple.gradient.stops)
            console.log(stop.position, stop.color);
        Qt.quit();
    }
}
