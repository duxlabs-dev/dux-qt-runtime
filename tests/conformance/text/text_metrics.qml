import QtQuick

Item {
    id: root

    function box(b) {
        return [b.x, b.y, b.width, b.height].map(r).join(" ");
    }

    TextMetrics {
        id: a
        font.family: "DM Serif Display"
        font.pixelSize: 30
        text: "Hello"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        function show() {
            console.log(r(a.advanceWidth), r(a.width), r(a.height), "|", box(a.boundingRect), "|", "'" + a.elidedText + "'", a.elide, a.elideWidth);
        }
        show();
        a.text = "A longer text";
        show();
        a.elide = Qt.ElideRight;
        show();
        a.elideWidth = 100;
        show();
        a.elide = Qt.ElideMiddle;
        show();
        a.font.pixelSize = 20;
        show();
        a.text = "";
        show();
        a.text = "two\nlines";
        show();
        a.elide = Qt.ElideNone;
        show();
        Qt.quit();
    }
}
