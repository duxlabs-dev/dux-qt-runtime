import QtQml

QtObject {
    Component.onCompleted: {
        const setter = { set(v) { this.taken = v }, configurable: true }
        const show = (name, a) => console.log(name, a.length, a.taken, Object.keys(a).join())

        Object.defineProperty(Array.prototype, "2", setter)
        let a = []
        for (let i = 0; i < 4; i++) a[i] = i
        show("loop", a)
        a = [0, 1]
        a[2] = 5
        show("once", a)
        a = [0, 1]
        a[a.length] = 6
        show("at length", a)
        delete Array.prototype[2]
        a = [0, 1]
        a[2] = 7
        show("gone", a)

        Object.defineProperty(Object.prototype, "0", setter)
        a = []
        a[0] = 1
        show("empty", a)
        delete Object.prototype[0]

        a = [0, 1, 2]
        Object.defineProperty(Object.prototype, "3", setter)
        a[3] = 3
        a[4] = 4
        show("object", a)
        delete Object.prototype[3]
        Qt.quit()
    }
}
