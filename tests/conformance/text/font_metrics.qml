import QtQuick

Item {
    function box(b) {
        return [b.x, b.y, b.width, b.height].map(r).join(" ");
    }

    FontMetrics {
        id: a
        font.family: "Google Sans Flex"
        font.pixelSize: 13
    }

    FontMetrics {
        id: b
        font.family: "DM Serif Display"
        font.pixelSize: 30
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        const names = ["ascent", "descent", "height", "leading", "lineSpacing", "minimumLeftBearing", "minimumRightBearing", "maximumCharacterWidth", "xHeight", "averageCharacterWidth", "underlinePosition", "overlinePosition", "strikeOutPosition", "lineWidth", "capitalHeight"];
        names.forEach(n => console.log(n, r(a[n]), r(b[n])));
        ["", " ", "Hello", "fi", "gjpqy", "Hello "].forEach(t => console.log("'" + t + "'", r(b.advanceWidth(t)), "|", box(b.boundingRect(t))));
        a.font.pixelSize = 20;
        names.forEach(n => console.log(n, r(a[n])));
        const long = "The quick brown fox jumps over the lazy dog";
        [Qt.ElideLeft, Qt.ElideRight, Qt.ElideMiddle, Qt.ElideNone].forEach(m => console.log(a.elidedText(long, m, 150)));
        console.log(a.elidedText(long, Qt.ElideRight, 1000), "'" + a.elidedText(long, Qt.ElideRight, 2) + "'", "'" + a.elidedText("", Qt.ElideRight, 100) + "'");
        Qt.quit();
    }
}
