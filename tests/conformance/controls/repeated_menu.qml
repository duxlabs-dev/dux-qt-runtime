import QtQuick
import QtQuick.Controls.Basic

Item {
    Menu {
        id: menu
        MenuItem { text: "head" }
        Repeater {
            id: repeater
            model: 2
            MenuItem { required property int index; text: "item" + index }
        }
        MenuItem { text: "tail" }
    }
    function report() {
        let titles = []
        for (let i = 0; i < menu.count; ++i) titles.push(menu.itemAt(i).text)
        console.log(menu.count, titles.join(" "))
    }
    Component.onCompleted: Qt.callLater(() => {
        report()
        repeater.model = 1
        report()
        repeater.model = 0
        report()
        Qt.quit()
    })
}
