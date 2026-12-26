import QtQuick
import QtQuick.Controls.Basic

Window {
    id: win
    visible: true
    width: 320; height: 160
    property var input: ["call run"]
    Item {
        x: 16; y: 16
        width: 288; height: 128
        Popup {
            id: p
            width: 216; height: 136
            enter: Transition {}
            exit: Transition {}
        }
    }

    function test(m, x, y) {
        p.margins = m
        p.x = x
        p.y = y
        p.open()
        console.log(p.x, p.y, p.width, p.height)
        p.close()
        console.log(p.x, p.y)
    }
    function run() {
        test(-1, 200, 30)
        test(0, 12, 12)
        test(4, -26, -21)
        test(6, 90, 50)
        test(2, 180, 90)
        p.margins = 0
        p.width = 120
        p.height = 8
        p.x = 130
        p.y = 12
        p.open()
        console.log(p.x, p.y)
        p.height = 136
        p.width = 216
        console.log(p.x, p.y)
        p.close()
        Qt.quit()
    }
}
