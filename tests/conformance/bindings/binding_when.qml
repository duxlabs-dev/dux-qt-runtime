import QtQuick

Item {
    id: root
    property int n: 3
    property int result: n
    Binding { id: overrideValue; target: root; property: "result"; value: 12; when: false }

    Component.onCompleted: {
        console.log(result)
        overrideValue.when = true
        n++
        console.log(result)
        overrideValue.when = false
        console.log(result)
        n++
        console.log(result)
        Qt.quit()
    }
}
