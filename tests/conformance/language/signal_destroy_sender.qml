import QtQuick

Item {
    Component {
        id: factory
        Item {
            signal ping()
            onPing: { console.log("destroy"); destroy() }
            Component.onDestruction: console.log("gone")
        }
    }

    Component.onCompleted: {
        let obj = factory.createObject(this)
        obj.ping.connect(() => console.log("other listener"))
        obj.ping()
        console.log("returned")
        Qt.callLater(Qt.quit)
    }
}
