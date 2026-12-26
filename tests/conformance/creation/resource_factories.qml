import QtQuick

Item {
    id: root
    property int n: 17
    QtObject { objectName: "first" }
    Component {
        id: make
        Item {
            property int answer: root.n
            Component.onCompleted: console.log("made", answer)
        }
    }
    Timer { objectName: "middle" }
    Component { id: other; QtObject {} }
    Component.onCompleted: {
        const c = make
        console.log(resources.length, resources[0].objectName, resources[1] === c, resources[2].objectName, resources[3] === other)
        let instance = c.createObject(root)
        n++
        console.log("again", c === make, instance.answer)
        Qt.quit()
    }
}
