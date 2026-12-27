import QtQml

QtObject {
    Component.onCompleted: {
        const x = Symbol("x"), none = Symbol(), empty = Symbol(""), registered = Symbol.for("r")
        console.log(x, none, empty, registered, Symbol.iterator, Symbol.toStringTag)
        console.log([x, 1], String(x), x.toString())
        for (const key of [x, none, empty, registered, Symbol.iterator, "text", 1]) {
            const o = { [key]() {}, plain: { [key]: () => 1 }, value: { [key]: function () {} } }
            const accessor = Object.getOwnPropertyDescriptor({ get [key]() { return 1 }, set [key](v) {} }, key)
            class Held { [key]() {} static [key]() {} }
            console.log(JSON.stringify([o[key].name, o.plain[key].name, o.value[key].name, accessor.get.name,
                                        accessor.set.name, Held[key].name, new Held()[key].name]))
        }
        try {
            (function () { "use strict"; x.y = 1 })()
        } catch (e) {
            console.log(e.name)
        }
        const frozen = Object.freeze({ [x]: 1 })
        try {
            (function () { "use strict"; frozen[x] = 2 })()
        } catch (e) {
            console.log(e.name)
        }
        try {
            null[x]
        } catch (e) {
            console.log(e.message)
        }
        try {
            ({})[x]()
        } catch (e) {
            console.log(e.message)
        }
        Qt.quit()
    }
}
