import QtQml

QtObject {
    id: root
    property int number: 3
    Component.onCompleted: {
        const loose = (o, k) => delete o[k]
        const strict = (o, k) => { "use strict"; return delete o[k] }
        const named = o => { "use strict"; return delete o.x }
        const show = (name, f) => {
            try {
                console.log(name, f())
            } catch (e) {
                console.log(name, e.name)
            }
        }
        const refusing = new Proxy({ x: 1 }, { deleteProperty() { return false } })
        const allowing = new Proxy({ x: 1 }, { deleteProperty(t, k) { return delete t[k] } })
        const throwing = new Proxy({ x: 1 }, { deleteProperty() { throw new Error("no") } })
        const frozen = new Proxy(Object.freeze({ x: 1 }), {})
        for (const [name, o] of [["refusing", refusing], ["frozen", frozen], ["throwing", throwing], ["allowing", allowing]]) {
            show(name + " sloppy", () => loose(o, "x"))
            show(name + " strict", () => strict(o, "x"))
            show(name + " named", () => named(o))
            show(name + " reflect", () => Reflect.deleteProperty(o, "x"))
        }
        show("frozen object reflect", () => Reflect.deleteProperty(Object.freeze({ x: 1 }), "x"))
        show("pop", () => [].pop.call(new Proxy([1, 2], { deleteProperty() { return false } })))
        Object.freeze(root)
        show("object sloppy", () => typeof loose(root, "number"))
        show("object strict", () => typeof strict(root, "number"))
        console.log(number)
        Qt.quit()
    }
}
