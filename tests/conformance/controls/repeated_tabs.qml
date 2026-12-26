import QtQuick
import QtQuick.Controls.Basic

Item {
    ListModel {
        id: choices
        ListElement { title: "A" }
        ListElement { title: "B" }
    }
    TabBar {
        id: bar
        width: 240
        Repeater {
            model: choices
            TabButton { required property string title; text: title }
        }
    }
    SwipeView {
        id: pages
        Repeater {
            model: choices
            Item { required property string title }
        }
    }
    function report() {
        console.log(bar.count, bar.currentIndex, bar.currentItem?.text, bar.itemAt(0)?.text)
        console.log(pages.count, pages.currentIndex, pages.currentItem?.title, pages.itemAt(0)?.title)
    }
    Component.onCompleted: Qt.callLater(() => {
        report()
        bar.currentIndex = pages.currentIndex = 1
        choices.insert(0, {title:"C"})
        report()
        choices.remove(0)
        report()
        choices.clear()
        report()
        Qt.quit()
    })
}
