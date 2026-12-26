import QtQuick

Item {
    FontLoader {
        id: escaped
        source: "../fonts/GoogleSansFlex%2D700.ttf"
    }

    FontLoader {
        id: resolved
        source: Qt.resolvedUrl("../fonts/DMSerifDisplay%2dRegular.ttf")
    }

    Component.onCompleted: {
        console.log(escaped.name, escaped.status, escaped.font.weight);
        console.log(resolved.name, resolved.status);
        Qt.quit();
    }
}
