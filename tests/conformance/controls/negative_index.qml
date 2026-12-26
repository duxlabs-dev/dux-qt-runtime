import QtQuick
import QtQuick.Controls.Basic
Window {
    width: 300; height: 300; visible: true
    TabBar { id: bar; TabButton { text: "a" } TabButton { text: "b" } TabButton { text: "c" } }
    Menu {
        id: menu
        MenuItem { text: "a"; action: Action { text: "a" } }
        MenuItem { text: "b" }
        MenuItem { text: "c" }
    }
    Menu { id: menus; Menu { title: "a" } Menu { title: "b" } }
    MenuBar { id: menuBar; Menu { title: "a" } Menu { title: "b" } }
    StackView { id: stack; initialItem: Item {} }
    Component { id: tab; TabButton {} }
    Component { id: entry; MenuItem {} }
    Component { id: action; Action {} }
    Component { id: submenu; Menu {} }
    function names(o) {
        const all = []
        for (let i = 0; i < o.count; i++) all.push(o.itemAt(i)?.text ?? o.menuAt(i)?.title)
        return all.join()
    }
    Component.onCompleted: {
        for (const [o, made] of [[bar, tab], [menu, entry]]) {
            console.log(o.itemAt(-1), o.itemAt(99))
            console.log(o.takeItem(-1), o.takeItem(99), names(o))
            for (const [from, to] of [[-1, 1], [99, 1], [0, -1], [0, 99], [1, 1], [2, 0]]) {
                o.moveItem(from, to)
                console.log("move", from, to, names(o))
            }
            o.insertItem(-1, made.createObject(null, {text: "x"}))
            console.log(names(o))
            o.insertItem(99, made.createObject(null, {text: "y"}))
            console.log(names(o))
        }
        console.log(menu.actionAt(-1), menu.takeAction(-1), names(menu))
        menu.insertAction(-1, action.createObject(menu, {text: "z"}))
        console.log(names(menu))
        console.log(menus.menuAt(-1), menus.takeMenu(-1), menus.count)
        menus.insertMenu(-1, submenu.createObject(menus, {title: "x"}))
        console.log(menus.menuAt(0).title, menus.menuAt(1).title, menus.menuAt(2).title)
        menuBar.insertMenu(-1, submenu.createObject(menuBar, {title: "x"}))
        console.log(menuBar.menuAt(-1), menuBar.menuAt(0).title, menuBar.menuAt(1).title, menuBar.menuAt(2).title)
        console.log(stack.get(-1), stack.get(99))
        Qt.quit()
    }
}
