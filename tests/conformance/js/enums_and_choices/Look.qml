pragma Singleton
import QtQuick

Item {
    id: root

    enum Side { Left, Right = 5, Far = -2 }
    enum Size { Small = 1, Large }

    property int side: Look.Side.Right
    property var sizes: ({ Small: "s", Large: "l" })
    property int asked: 0
    readonly property QtObject lengths: QtObject {
        property real small: 1.5
        property var none: null
    }

    function named(token) {
        asked++;
        return token === "mono" || token === "ui" ? token : "";
    }
}
