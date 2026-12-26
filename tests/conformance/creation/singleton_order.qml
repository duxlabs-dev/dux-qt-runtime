import QtQuick
import "singleton_order"

Item {
    property int first: { console.log("read"); return Store.amount }
    Item { Component.onCompleted: console.log("child", Store.amount) }
    Component.onCompleted: { console.log("root", first); Qt.quit() }
    Component.onDestruction: console.log("root destroy")
}
