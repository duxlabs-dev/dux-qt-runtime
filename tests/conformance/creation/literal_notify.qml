import QtQuick

Item {
    property int n: 12
    property string label: "literal"
    onNChanged: console.log("n", n)
    onLabelChanged: console.log("label", label)

    Component.onCompleted: {
        console.log("complete", n, label)
        Qt.quit()
    }
}
