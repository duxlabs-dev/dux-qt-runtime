import QtQuick
Item { id: root
    function h(x: string, y) { return typeof x }
    function k(x: string, y: var) { return typeof x }
    function l(x, y: string) { return typeof y + typeof x}
    function m(x: string, y): string { return x + typeof x }
    function n(x, y): string { return 5 }
    function o(x: string) { return typeof x }
    Component.onCompleted: { console.log(h(1, 2)); console.log(h(1)); console.log(k(1, 2)); console.log(l(1, 2)); console.log(m(1, 2)); console.log(typeof n(1)); console.log(o(1)); console.log(o()); console.log(k(1)); Qt.quit() }
}
