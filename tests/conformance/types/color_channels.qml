import QtQuick

Item {
    property color tint: "#80804020"

    Component.onCompleted: {
        console.log(tint, tint.r, tint.g, tint.b, tint.a)
        console.log(Qt.colorEqual(tint, "#80804020"), Qt.lighter("red", 1.5), Qt.darker("white", 2))
        Qt.quit()
    }
}
