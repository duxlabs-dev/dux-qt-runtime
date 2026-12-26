import QtQuick
import QtQuick.Controls.Basic as B
import QtQuick.Controls.Fusion as F
import QtQuick.Controls.Material as M
Item {
    id: top
    width: 900
    height: 400
    property var boxes: []
    Component { id: basic; B.DialogButtonBox { font.family: "Google Sans Flex"; font.pixelSize: 12 } }
    Component { id: fusion; F.DialogButtonBox { font.family: "Google Sans Flex"; font.pixelSize: 12 } }
    Component { id: material; M.DialogButtonBox { font.family: "Google Sans Flex"; font.pixelSize: 12 } }
    Component { id: small; B.Button { font.family: "Google Sans Flex"; font.pixelSize: 12; implicitWidth: 50; implicitHeight: 20 } }
    function places(b) {
        let p = []
        for (let i = 0; i < b.count; i++) {
            const m = b.itemAt(i), at = m.mapToItem(b, 0, 0)
            p.push([Math.round(at.x), Math.round(at.y), m.text, Math.round(m.width), Math.round(m.height), m.flat])
        }
        return JSON.stringify(p.sort((a, b) => a[0] - b[0]))
    }
    Component.onCompleted: {
        const some = B.DialogButtonBox.Save | B.DialogButtonBox.Close | B.DialogButtonBox.Ok | B.DialogButtonBox.Reset
        for (const c of [basic, fusion, material]) {
            for (const more of [{}, { width: 700 }, { width: 300, alignment: Qt.AlignRight }, { width: 700, alignment: 0 },
                                { width: 700, height: 200, alignment: Qt.AlignRight | Qt.AlignVCenter },
                                { width: 700, height: 200, alignment: Qt.AlignHCenter | Qt.AlignBottom }])
                boxes.push(c.createObject(top, Object.assign({ standardButtons: some }, more)))
            boxes.push(c.createObject(top, { standardButtons: B.DialogButtonBox.Ok, width: 700 }))
            boxes.push(c.createObject(top, { width: 300 }))
        }
        boxes.push(basic.createObject(top, { standardButtons: some, delegate: small }))
        wait.start()
    }
    Timer {
        id: wait
        interval: 100
        onTriggered: {
            for (const b of top.boxes)
                console.log(b.buttonLayout, b.alignment, b.spacing, b.padding, b.topPadding, b.implicitWidth.toFixed(1), b.implicitHeight, top.places(b))
            Qt.quit()
        }
    }
}
