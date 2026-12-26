import QtQuick

// Which conversions of a number to a font's whole ones round, and which cut.
Item {
    id: root

    property real size: 45.6
    property int whole
    property font f: Qt.font({ pixelSize: 45.6, family: "Test" })
    property font g
    g.pixelSize: size
    g.weight: 500

    Text { id: bound; font.pixelSize: root.size }
    Text { id: literal; font.pixelSize: 45.6 + 0 }
    Text { id: grouped; font { pixelSize: root.size / 2; weight: 400 + 0.6 } }

    Component.onCompleted: {
        console.log(whole, f.pixelSize, g.pixelSize, g.weight);
        console.log(bound.font.pixelSize, literal.font.pixelSize, grouped.font.pixelSize, grouped.font.weight);
        for (const n of [0.4, 0.5, 1.5, 2.5, 13.49, 13.5, 13.999]) {
            bound.font.pixelSize = n;
            g.pixelSize = n;
            whole = n;
            console.log(n, bound.font.pixelSize, g.pixelSize, whole);
        }
        root.size = 20.5;
        console.log(bound.font.pixelSize, g.pixelSize);
        Qt.quit();
    }
}
