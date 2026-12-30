import QtQuick
import QtQuick.Controls.Basic
Window {
    width: 300; height: 300; visible: true
    TabBar { id: bar; TabButton {} TabButton {} TabButton {} }
    function show() { console.log(bar.count, bar.currentIndex, bar.itemAt(0).checked, bar.itemAt(1).checked) }
    Component.onCompleted: {
        const tab = bar.takeItem(1)
        console.log(tab.TabBar.index, tab.TabBar.tabBar)
        tab.checked = true
        show()
        tab.checked = false
        bar.insertItem(1, tab)
        console.log(tab.TabBar.index, tab.TabBar.tabBar === bar)
        show()
        tab.checked = true
        show()
        Qt.quit()
    }
}
