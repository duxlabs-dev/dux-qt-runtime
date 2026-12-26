import QtQuick

Item {
    property bool done: false

    FontInfo { id: info; font.family: "DejaVu Sans" }
    Text { id: label; text: "x"; font.family: "DejaVu Sans" }

    Component.onCompleted: {
        for (const weight of [100, 400, 401, 500, 600, 700]) {
            info.font.weight = weight;
            label.font.weight = weight;
            console.log(weight, info.bold, label.fontInfo.bold, label.font.bold);
        }
        done = true;
    }
}
