import QtQuick
import QtQuick.Controls.Basic
Window {
    id: win
    width: 300; height: 300; visible: true
    property bool ended: false
    function gone(name) { if (!ended) console.log("destroyed", name) }
    Item { id: home; TabButton { id: foreignTab } MenuItem { id: foreignItem } }
    component Tab: TabButton { Component.onDestruction: win.gone(objectName) }
    component Entry: MenuItem { Component.onDestruction: win.gone(objectName) }
    component Submenu: Menu { Component.onDestruction: win.gone(objectName) }
    TabBar { id: bar; Tab { id: removedTab; objectName: "removed tab" } Tab { id: takenTab; objectName: "taken tab" } Tab { objectName: "kept tab" } }
    Menu {
        id: menu
        Entry { id: removedItem; objectName: "removed item" }
        Submenu { id: removedMenu; objectName: "removed menu" }
        Entry { id: takenItem; objectName: "taken item" }
        Submenu { id: takenMenu; objectName: "taken menu" }
    }
    Component { id: made; Tab { objectName: "made tab" } }
    Component.onCompleted: {
        bar.removeItem(foreignTab)
        menu.removeItem(foreignItem)
        console.log(foreignTab.parent === home, foreignItem.parent === home, bar.count, menu.count)
        bar.removeItem(null)
        bar.takeItem(1)
        const tab = made.createObject(null)
        bar.addItem(tab)
        bar.removeItem(tab)
        bar.removeItem(removedTab)
        console.log(bar.count, bar.itemAt(0).objectName)
        menu.takeItem(2)
        menu.takeMenu(2)
        menu.removeItem(removedItem)
        console.log(menu.count)
        later.start()
    }
    Timer {
        id: later
        interval: 100
        onTriggered: {
            console.log("then")
            menu.removeMenu(removedMenu)
            console.log(menu.count)
            end.start()
        }
    }
    Timer { id: end; interval: 100; onTriggered: { win.ended = true; Qt.quit() } }
}
