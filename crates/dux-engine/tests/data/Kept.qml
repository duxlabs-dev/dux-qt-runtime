import QtQml

// What a function read of its object's scope has to be read again after anything that can change it.
QtObject {
    id: root

    property int n: 0
    property string name: "a"
    property var list: [1, 2]
    property int doubled: n * 2
    property QtObject child: QtObject {
        property int v: 1
        function bump() {
            root.n += 10
            v += 1
        }
    }
    signal ping
    onPing: n += 100
    onNChanged: name = (name + n).slice(-8)

    function add(k) {
        n += k
        return n
    }
    function own() {
        const r = []
        for (let i = 0; i < 3; i++) {
            r.push(n, doubled, name)
            n++
            r.push(n, doubled, name)
        }
        return r.join()
    }
    function byName() {
        const r = []
        for (let i = 0; i < 3; i++) {
            r.push(n, doubled)
            root["n"] = n + 2
            r.push(n, doubled)
        }
        return r.join()
    }
    function byChild() {
        const r = []
        for (let i = 0; i < 3; i++) {
            r.push(n, child.v)
            child.bump()
            r.push(n, child.v, name)
        }
        return r.join()
    }
    function bySignal() {
        const r = []
        for (let i = 0; i < 2; i++) {
            r.push(n)
            ping()
            r.push(n, doubled)
        }
        return r.join()
    }
    function byFunction() {
        const r = []
        for (let i = 0; i < 3; i++)
            r.push(n, add(5), n, doubled)
        return r.join()
    }
    function byCallback() {
        return [1, 2, 3].map(x => {
            const was = n
            root.n = was + x
            return [was, n, doubled]
        }).join()
    }
    function byGetter() {
        const o = { get x() { n++; return n } }
        return [n, o.x, n, o.x, n].join()
    }
    function byReplace() {
        return "aaa".replace(/a/g, m => m + n++) + n
    }
    function byValue() {
        const o = { valueOf() { n += 3; return 1 } }
        const r = []
        for (let i = 0; i < 2; i++)
            r.push(n, o + 1, n)
        return r.join()
    }
    function ofList() {
        const r = []
        for (let i = 0; i < 2; i++) {
            r.push(list.length)
            list = list.concat(0)
            r.push(list.length)
            list.push(7)
            r.push(list.length)
        }
        return r.join()
    }
    function byChildReplaced() {
        const was = child
        const r = [child.v === was.v]
        child = null
        r.push(child === null)
        child = was
        r.push(child === was)
        return r.join()
    }
}
