import QtQuick

QtObject {
    function typed(x: int, y: string) { console.log(arguments.length, x, typeof y, y, arguments[2]) }
    function untyped(x): int { console.log(arguments.length, x, arguments[1]); return 0 }
    Component.onCompleted: {
        typed()
        typed(3.75)
        typed(2, null, 3)
        typed(2, NaN)
        typed(2, Infinity)
        untyped()
        untyped(1, 2)
        Qt.quit()
    }
}
