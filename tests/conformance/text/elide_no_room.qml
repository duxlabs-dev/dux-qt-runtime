import QtQuick

Item {
    id: root
    width: 100; height: 100
    component Probe: Text {
        property string name
        font.family: "Google Sans Flex"
        font.pixelSize: 10
        text: "two words"
        elide: Text.ElideRight
    }
    component Set: Item {
        property real w
        Probe { name: "right"; width: parent.w }
        Probe { name: "left"; width: parent.w; elide: Text.ElideLeft }
        Probe { name: "middle"; width: parent.w; elide: Text.ElideMiddle }
        Probe { name: "wrap"; width: parent.w; wrapMode: Text.WordWrap }
        Probe { name: "lines"; width: parent.w; wrapMode: Text.WordWrap; maximumLineCount: 1 }
        Probe { name: "broken"; width: parent.w; text: "a\nb" }
        Probe { name: "short"; width: 40; height: parent.w; wrapMode: Text.WordWrap }
        Probe { name: "flat"; width: 40; height: parent.w }
        Probe { name: "flat left"; width: 40; height: parent.w; elide: Text.ElideLeft }
        Probe { name: "flat lines"; width: 40; height: parent.w; maximumLineCount: 2; wrapMode: Text.WordWrap }
        Probe { name: "flat only"; height: parent.w }
        Probe { name: "styled"; width: parent.w; textFormat: Text.StyledText }
        Probe { name: "none"; width: parent.w; elide: Text.ElideNone }
    }
    Set { id: a; w: -20 }
    Set { id: b; w: 0 }
    Set { id: c; w: 2 }
    Set { id: d; w: 60 }
    Column { id: col; Probe { width: -20; wrapMode: Text.WordWrap } Rectangle { width: 5; height: 3 } }
    Component.onCompleted: {
        const told = t => [t.name, t.width, t.height > 0, t.contentHeight > 0, t.contentWidth > 0, t.lineCount, t.truncated].join(" ")
        const all = (title, s) => { for (const t of Array.from(s.children)) console.log(title, told(t)) }
        for (const s of [a, b, c, d]) all("first", s)
        console.log("column", col.implicitHeight)
        d.w = -20
        all("narrowed", d)
        d.w = 60
        all("widened", d)
        Qt.quit()
    }
}
