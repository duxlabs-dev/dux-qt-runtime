import QtQuick

Item {
    Component {
        id: make
        Item {
            required property int amount
            Component.onCompleted: console.log("child", amount)
        }
    }
    property var task
    function report(status) {
        console.log("status", status, task.object && task.object.amount)
        if (status !== Component.Loading) Qt.quit()
    }

    Component.onCompleted: {
        console.log("before")
        task = make.incubateObject(this, {amount: 5}, Qt.Asynchronous)
        console.log("returned", task.status)
        if (task.status === Component.Loading) task.onStatusChanged = report
        else report(task.status)
    }
}
