import QtQuick

Item {
    FontLoader {
        id: a
        source: "../fonts/DMSerifDisplay-Regular.ttf"
    }

    FontLoader {
        id: b
        source: "../fonts/GoogleSansFlex-700.ttf"
        onStatusChanged: console.log("status", status)
        onNameChanged: console.log("name", name)
    }

    FontLoader {
        id: none
    }

    Text {
        id: t
        font: b.font
    }


    Component.onCompleted: {
        console.log(a.name, a.status, a.source, a.font.family, a.font.weight);
        console.log(b.name, b.status, b.font.family, b.font.weight, b.font.bold);
        console.log(t.font.family, t.font.weight);
        console.log("'" + none.name + "'", none.status, "'" + none.source + "'");
        b.source = "missing.ttf";
        console.log("'" + b.name + "'", b.status);
        b.source = "../fonts/DMSerifDisplay-Regular.ttf";
        console.log(b.name, b.status);
        Qt.quit();
    }
}
