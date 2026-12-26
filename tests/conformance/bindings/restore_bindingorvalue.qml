import QtQuick

Item {
    id: root
    property int n: 4
    property int live: n * 2
    property int fixed: 2
    property bool active: false
    Binding { target: root; property: "live"; value: 20; when: root.active; restoreMode: Binding.RestoreBindingOrValue }
    Binding { target: root; property: "fixed"; value: 30; when: root.active; restoreMode: Binding.RestoreBindingOrValue }

    Component.onCompleted: {
        active = true
        console.log(live, fixed)
        n++
        active = false
        console.log(live, fixed)
        n++
        console.log(live, fixed)
        Qt.quit()
    }
}
