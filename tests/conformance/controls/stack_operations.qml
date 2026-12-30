import QtQuick
import QtQuick.Controls.Basic
Window {
    id: win
    width: 400; height: 400; visible: true
    component Fade: Transition {
        property string name
        id: fade
        PropertyAction { property: "objectName"; value: fade.name }
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 20 }
    }
    StackView {
        id: stack
        anchors.fill: parent
        pushEnter: Fade { name: "pushEnter" }
        pushExit: Fade { name: "pushExit" }
        popEnter: Fade { name: "popEnter" }
        popExit: Fade { name: "popExit" }
        replaceEnter: Fade { name: "replaceEnter" }
        replaceExit: Fade { name: "replaceExit" }
    }
    Component { id: page; Item {} }
    property var steps: []
    property string told
    property bool moved
    function after(pages, what, act) { steps.push([pages, what, act]) }
    Timer {
        interval: 1; repeat: true; running: true
        onTriggered: {
            if (stack.busy) return
            if (win.told) console.log(win.told, win.moved ? stack.currentItem?.objectName : "")
            if (!win.steps.length) return Qt.quit()
            const [pages, what, act] = win.steps.shift()
            stack.clear(StackView.Immediate)
            for (let i = 0; i < pages; i++) stack.push(page, {}, StackView.Immediate)
            const given = act()
            win.moved = stack.busy
            win.told = [what, given ? "page" : given, stack.depth, stack.busy].join(" ")
        }
    }
    Component.onCompleted: {
        const operations = {Transition: StackView.Transition, Immediate: StackView.Immediate,
            PushTransition: StackView.PushTransition, ReplaceTransition: StackView.ReplaceTransition,
            PopTransition: StackView.PopTransition}
        for (const name in operations) {
            const operation = operations[name]
            after(1, "push " + name, () => stack.push(page, operation))
            after(1, "pushItem " + name, () => stack.pushItem(page, {}, operation))
            after(1, "replace " + name, () => stack.replace(page, operation))
            after(1, "replaceCurrentItem " + name, () => stack.replaceCurrentItem(page, {}, operation))
            after(3, "pop " + name, () => stack.pop(operation))
            after(3, "pop null " + name, () => stack.pop(null, operation))
            after(3, "popCurrentItem " + name, () => stack.popCurrentItem(operation))
            after(3, "popToIndex " + name, () => stack.popToIndex(0, operation))
            after(3, "popToItem " + name, () => stack.popToItem(stack.get(0), operation))
            after(3, "clear " + name, () => stack.clear(operation))
        }
        after(1, "push", () => stack.push(page))
        after(1, "replace", () => stack.replace(page))
        after(3, "pop", () => stack.pop())
        after(3, "popCurrentItem", () => stack.popCurrentItem())
        after(3, "popToIndex", () => stack.popToIndex(1))
        after(3, "popToItem", () => stack.popToItem(stack.get(1)))
        after(3, "clear", () => stack.clear())
        after(1, "popCurrentItem of the last", () => stack.popCurrentItem())
        after(0, "push on empty", () => stack.push(page))
        after(0, "push Transition on empty", () => stack.push(page, StackView.Transition))
        after(0, "replace on empty", () => stack.replace(page))
        after(0, "replace Transition on empty", () => stack.replace(page, StackView.Transition))
    }
}
