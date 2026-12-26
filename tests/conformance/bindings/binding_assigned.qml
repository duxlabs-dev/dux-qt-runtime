import QtQuick
Item {
    id: root
    property bool one: false
    property int n: 1
    Item { id: i; property real q: root.n * 10; property real r: root.n * 10; property var v: root.n }
    Binding { target: i; property: "q"; when: root.one; value: 4 }
    Binding { target: i; property: "r"; when: root.one; value: root.n + 500 }
    Binding { target: i; property: "v"; when: root.one; value: ({a: root.n}) }
    function show(m) { console.log(m, i.q, i.r, JSON.stringify(i.v)) }
    Component.onCompleted: {
        show("0")
        one = true; show("one")
        n = 2; show("n2")
        i.q = 9; i.r = 7
        n = 3; show("n3")
        i.r = 7
        one = false; show("off")
        n = 4; show("n4")
        one = true; show("on")
        i.q = Qt.binding(() => root.n * 1000)
        show("bound")
        one = false; show("off")
        Qt.quit()
    }
}
