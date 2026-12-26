import QtQuick

Item {
    Component {
        id: make
        Item {
            property int n: 1
            property int result: { console.log("eval", n); return 2 * n }
            onNChanged: console.log("n", n)
            onResultChanged: console.log("result", result)
            Component.onCompleted: console.log("created", n, result)
        }
    }

    Component.onCompleted: {
        console.log("before")
        let obj = make.createObject(this, {n: 7})
        console.log("after", obj.result)
        Qt.quit()
    }
}
