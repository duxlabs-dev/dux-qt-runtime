import QtQuick
QtObject {
    function single(x: int) { return x * 2 }
    function noResult(x: int) {}
    function identity(x: var) { return x }
    function explicit(x: int): void { return x }
    function reads() { return single(4) }
    property int value: single(3)
    Component.onCompleted: {
        console.log(value, single(5))
        single(6)
        noResult(3)
        console.log(identity(null),identity(false),identity("hi"),identity(undefined))
        console.log(reads(), explicit(9))
        Qt.quit()
    }
}
