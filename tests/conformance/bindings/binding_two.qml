import QtQuick
Item {
    id: root
    property bool one: false
    property bool two: false
    Item { id: i; height: 1; property real q: 1; property int r: 0; property string s: "a" }
    Binding { target: i; property: "height"; when: root.one; value: 4 }
    Binding { target: i; property: "height"; when: root.two; value: 8 }
    Binding { target: i; property: "q"; when: root.one; value: 4; restoreMode: Binding.RestoreValue }
    Binding { target: i; property: "r"; when: root.one; value: "nan" }
    Binding { target: i; property: "s"; when: root.one; value: undefined }
    function show(m) { console.log(m, i.height, i.q, i.r, i.s) }
    Component.onCompleted: {
        show("0")
        one = true; show("one")
        two = true; show("both")
        one = false; show("two")
        two = false; show("none")
        i.q = 9
        one = true; i.q = 10; one = false; show("none")
        Qt.quit()
    }
}
