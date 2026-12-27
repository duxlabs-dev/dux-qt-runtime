import QtQml

QtObject {
    function loose(o, key) {
        o[key] = 2
        return Object.keys(o).length
    }
    function strict(o, key) {
        "use strict"
        try {
            o[key] = 2
        } catch (e) {
            return e.name + " " + Object.keys(o).length
        }
        return Object.keys(o).length
    }
    function both(make, key) { return [loose(make(), key), strict(make(), key)] }
    function named(o) {
        "use strict"
        try {
            o.k = 2
        } catch (e) {
            return e.name + " " + o.k
        }
        return o.k
    }
    Component.onCompleted: {
        const frozen = Object.freeze({ k: 1 })
        const sealed = Object.seal({ k: 1 })
        const list = Object.freeze([1])
        console.log("frozen", both(() => Object.create(frozen), "k"), both(() => Object.create(frozen), "other"))
        console.log("further up", both(() => Object.create(Object.create(frozen)), "k"))
        console.log("sealed", both(() => Object.create(sealed), "k"))
        console.log("read-only", both(() => Object.create(Object.defineProperty({}, "k", { value: 1 })), "k"))
        console.log("setter", both(() => Object.create(Object.freeze({ set k(v) {} })), "k"))
        console.log("element", both(() => Object.create(list), 0), both(() => Object.create(list), 1))
        console.log("open element", both(() => Object.create([1]), 0))
        console.log("class", both(() => { class A {} A.prototype.k = 1; Object.freeze(A.prototype); return new A() }, "k"))
        console.log(named(Object.create(frozen)), named(Object.create(sealed)))
        Qt.quit()
    }
}
