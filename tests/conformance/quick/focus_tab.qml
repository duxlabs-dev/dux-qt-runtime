import QtQuick

Window {
    id: win
    width: 200; height: 100; visible: true
    property var input: ["key Tab", "key Tab", "key Tab", "key Tab", "key Backtab shift", "call stop", "key Tab", "key Tab", "call chain"]
    onActiveFocusItemChanged: console.log("item", activeFocusItem?.objectName)
    contentItem.objectName: "content"
    component One: Item { activeFocusOnTab: true; width: 10; height: 10 }
    One { id: a; objectName: "a" }
    FocusScope { objectName: "scope"; One { id: b; objectName: "b" } One { id: c; objectName: "c"; focus: true } }
    One { objectName: "hidden"; visible: false }
    One { objectName: "disabled"; enabled: false }
    Item { One { id: d; objectName: "d" } }
    Item { objectName: "plain"; width: 10; height: 10 }
    function stop() { console.log("stop"); c.activeFocusOnTab = false; a.forceActiveFocus() }
    function chain() { console.log(a.nextItemInFocusChain().objectName, a.nextItemInFocusChain(false).objectName, d.nextItemInFocusChain(true).objectName, b.nextItemInFocusChain(false).objectName, win.contentItem.nextItemInFocusChain().objectName) }
}
