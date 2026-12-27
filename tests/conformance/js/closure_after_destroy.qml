import QtQuick

Item {
    property var saved
    Component {
        id: make
        QtObject {
            property int n: 12
            function capture() {
                let local = n
                return () => [local, n]
            }
            Component.onDestruction: console.log("destroy")
        }
    }
    Timer {
        interval: 20; running: true
        onTriggered: {
            try { console.log(saved()) } catch (e) { console.log(String(e)) }
            Qt.quit()
        }
    }

    Component.onCompleted: {
        let obj = make.createObject(this)
        saved = obj.capture()
        console.log(saved())
        obj.destroy()
    }
}
