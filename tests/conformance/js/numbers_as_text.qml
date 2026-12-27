import QtQuick
Item {
    id: root
    property string s
    property real n: 0
    property string viaReal: n
    property string viaVar: v
    property var v
    Text { id: t; text: root.n }
    Component.onCompleted: {
        for (const x of [123456789, 1234567.5, 2147483647, 2147483648, 4294967296, 1735300000000, 1735300000123, 1e12, 1e15, 1e16, 123e15, 12345678901234567890, 1e20, 1e21, 1.5e22, 1e-4, 1e-5, 1.5e-5, 1e-6, 1.5e-7, 0.1 + 0.2, 1 / 3, 100000000000.5, -1e12, -0, 5e-324, 3e9, 1200000000000, 30000000000]) {
            s = x; n = x; v = x
            console.log(s, viaReal, viaVar, t.text, [x].join())
        }
        Qt.quit()
    }
}
