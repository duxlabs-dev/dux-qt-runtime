import QtQuick
Item { id: root
    function c(x: int, y: real): real { return arguments.length }
    function d(x: Item): bool { return x === null }
    function e(x: list<int>): string { return typeof x + x.length }
    function f(x: string): string { return x }
    function g(x: var): string { return typeof x }
    property int q: c()
    Component.onCompleted: { console.log(q, c()); console.log(c(1,2,3)); console.log(d()); console.log(e()); console.log(f()); console.log(g()); Qt.quit() }
}
