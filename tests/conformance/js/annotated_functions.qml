import QtQuick
Item { id: root
    function a(x: string) { return x }
    function b(x: int) { return 5 }
    function c() { return 5 }
    function d(x: string) { console.log("d") }
    function e(x: list<int>) { return x }
    function h(x: string, y) { return x }
    function i(x: Item) { return x }
    Component.onCompleted: { console.log(a("x"), b(3), c(), d("x"), e([1]), h("a"), i(root)); const f = a; f("y"); [1].map(b); root.a("v"); b(2); Qt.quit() }
}
