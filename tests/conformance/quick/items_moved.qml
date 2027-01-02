import QtQuick

// Items that go from one parent to another, each way there is to do that, and who is told of it in what order. What
// nobody listens to comes to the same.
Item {
    id: root
    width: 100; height: 100

    component Told: Item {
        property var then: null
        property string heard: ""
        function tell(what) {
            log.push(objectName + "." + what + "(" + root.names(this) + ")")
            const f = then
            if (f && heard === what) { then = null; f() }
        }
        onParentChanged: tell("parent:" + (parent?.objectName ?? null))
        onChildrenChanged: tell("children")
        // Here the new parent's is told of before `parentChanged`, in Qt after it.
        onVisibleChildrenChanged: shown.push(objectName + "(" + Array.from(visibleChildren, c => c.objectName).join("") + ")")
        onVisibleChanged: tell("visible:" + visible)
        onEnabledChanged: tell("enabled:" + enabled)
        Component.onDestruction: console.log("gone", objectName, parent?.objectName)
    }
    property var log: []
    property var shown: []

    Item { id: a; objectName: "a" }
    Item { id: b; objectName: "b"; x: 10 }
    Item { id: hidden; objectName: "hidden"; visible: false }
    Item { id: disabled; objectName: "disabled"; enabled: false }
    Told { id: from; objectName: "from" }
    Told { id: to; objectName: "to" }
    Item { id: other; objectName: "other" }
    Item { id: plain; objectName: "p"; width: 5; height: 5 }
    Item { id: second; objectName: "s"; x: 20; width: 5; height: 5 }
    Told { id: told; objectName: "t"; width: 5; height: 5 }
    FocusScope { id: scope; objectName: "scope"; Item { id: focused; objectName: "f"; focus: true } }
    Component { id: kid; Told {} }
    Component { id: count; QtObject { property Item of; property int n: of.children.length; property bool shown: plain.visible } }

    function names(item) { return Array.from(item.children, c => c.objectName || "?").join("") }
    function run(what, change) {
        log = []; shown = []
        change()
        const state = i => `${i.parent?.objectName ?? null} ${i.visible} ${i.enabled}`
        console.log(what, "|", state(plain), "|", state(told), "|", [a, b, hidden, disabled, from, to, other].map(names).join(), "|", log.join(" "), "|", shown.join(" "))
    }
    // Every way, with an item and parents that somebody hears and with others.
    function ways(item, one, two) {
        const name = `${item.objectName} ${one.objectName} ${two.objectName} `, held = two.data
        run(name + "parent", () => { item.parent = one })
        run(name + "on", () => { item.parent = two })
        run(name + "same", () => { item.parent = two })
        run(name + "none", () => { item.parent = null })
        run(name + "none again", () => { item.parent = null })
        run(name + "children", () => one.children.push(item))
        run(name + "data", () => two.data.push(item))
        run(name + "pop", () => { two.data.pop() })
        run(name + "held", () => { held.push(item, second); held.push(item) })
        run(name + "held pop", () => { held.pop(); held.pop() })
        // Here the parent is told once more, when the whole list is in.
        if (one !== from) run(name + "list", () => { one.children = [second, item] })
        run(name + "length", () => { one.children.length = 0 })
    }

    Component.onCompleted: {
        ways(plain, a, b)
        ways(plain, from, to)
        ways(plain, hidden, disabled)
        ways(told, a, b)
        ways(told, from, to)
        ways(told, hidden, disabled)

        // Written by itself too.
        run("hidden itself", () => { plain.visible = false; plain.parent = a; plain.parent = hidden; plain.visible = true; plain.parent = b })
        run("disabled itself", () => { plain.enabled = false; plain.parent = disabled; plain.parent = a; plain.enabled = true })

        // A look that leaves no trace, and one that stays.
        run("box", () => { log.push(b.childrenRect.width); plain.parent = b; log.push(b.childrenRect.width); second.parent = b; log.push(b.childrenRect.width); plain.parent = second.parent = a; log.push(b.childrenRect.width) })
        const counted = count.createObject(root, { of: b })
        run("counted", () => { plain.parent = b; log.push(counted.n, counted.shown); plain.parent = hidden; log.push(counted.n, counted.shown) })
        counted.destroy()

        // It moves itself on while the move is being told of. Qt misses that it was shown in the one in between.
        const on = (who, what, f) => { who.heard = what; who.then = f }
        for (const what of ["parent:to", "visible:false"])
            for (const where of [other, null])
                run(`t ${what} ${where?.objectName}`, () => { told.parent = from; on(told, what, () => { told.parent = where }); told.parent = what === "parent:to" ? to : hidden; told.then = null; told.parent = other; shown = [] })

        // The focus of a scope goes with it.
        scope.focus = true
        run("focus", () => { log.push(focused.focus); focused.parent = to; log.push(focused.focus, scope.focus); focused.parent = null; log.push(focused.focus); focused.parent = scope; log.push(focused.focus) })
        run("another focus", () => { told.focus = true; log.push(scope.focus); told.parent = scope; log.push(told.focus, focused.focus, scope.focus); told.parent = other; log.push(told.focus, focused.focus) })

        // Who hears that it is mirrored now may begin to listen for its parent.
        run("mirrored", () => { mirrored.parent = mirror })

        // Ends where it was taken to, also on the way.
        const made = name => kid.createObject(root, { objectName: name })
        const one = made("k1"), two = made("k2"), three = made("k3")
        run("ending", () => { one.parent = a; one.parent = b; one.destroy(); two.parent = from; on(from, "children", () => two.destroy()); two.parent = to; three.parent = b; three.parent = null; three.destroy() })
        later.start()
    }
    Item { id: mirrored; LayoutMirroring.onEnabledChanged: parentChanged.connect(() => root.log.push("moved")) }
    Item { id: mirror; LayoutMirroring.enabled: true; LayoutMirroring.childrenInherit: true }
    Timer { id: later; interval: 1; onTriggered: { root.ways(plain, a, b); root.ways(told, from, to); Qt.quit() } }
}
