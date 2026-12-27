import QtQuick

Item {
    function scale(x: int, y: real): int { console.log(typeof x, x, typeof y, y); return x * y }

    Component.onCompleted: {
        console.log(scale(3.8, 1.5), scale("4", 2))
        Qt.quit()
    }
}
