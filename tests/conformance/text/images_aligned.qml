import QtQuick

Item {
    id: root
    function r(n) { return Number(n).toFixed(1); }
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount);
    }
    function img(h, align, w) { return `<img src="images/red.png" width="${w ?? 12}" height="${h}" align="${align}">`; }
    component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 13; textFormat: Text.StyledText }
    T { id: t }
    T { id: narrow; width: 30; wrapMode: Text.WordWrap }
    T { id: big; font.pixelSize: 30 }

    Component.onCompleted: {
        for (const h of [4, 10, 13, 17, 20, 40]) {
            for (const a of ["top", "middle", "bottom", ""]) {
                for (const [n, x] of [["free", t], ["narrow", narrow], ["big", big]]) {
                    x.text = `a ${img(h, a)} b`;
                    size([h, a, n].join(" "), x);
                }
            }
        }
        const more = {
            mixed: `a ${img(40, "middle")} b ${img(60, "top")} c ${img(20, "bottom")}`,
            alone: img(40, "top"),
            second: `a<br>${img(40, "top")} b<br>c`,
            wide: `a ${img(20, "middle", 200)} b`,
        };
        for (const k in more) {
            for (const [n, x] of [["free", t], ["narrow", narrow], ["big", big]]) {
                x.text = more[k];
                size(k + " " + n, x);
            }
        }
        Qt.quit();
    }
}
