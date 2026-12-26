import QtQuick

Item {
    property bool done: false

    FontInfo { id: a; font.family: "DejaVu Sans"; font.pixelSize: 20; font.bold: true }
    FontInfo { id: b; font.family: "DejaVu Sans Mono"; font.pixelSize: 12 }
    FontInfo { id: c; font.family: "No Such Font"; font.pixelSize: 12 }

    function show(i) {
        console.log(i.family, i.styleName, i.pixelSize, i.pointSize.toFixed(2), i.italic, i.weight, i.bold, i.fixedPitch, i.style);
    }

    Component.onCompleted: {
        show(a);
        show(b);
        console.log(c.family !== "No Such Font");
        b.font.family = "DejaVu Sans";
        show(b);
        done = true;
    }
}
