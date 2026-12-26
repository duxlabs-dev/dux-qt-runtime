import QtQuick

// What becomes of a value for a parameter that is a list.
Item {
    id: top
    property list<int> ints: [3, 1, 2]
    property list<string> names: ["x"]
    function whole(x: list<int>): list<int> { return x }
    function text(x: list<string>): list<string> { return x }
    function flags(x: list<bool>): list<bool> { return x }
    function days(x: list<date>): list<date> { return x }
    function addresses(x: list<url>): list<url> { return x }
    function objects(x: list<QtObject>): list<QtObject> { return x }
    function result(x): list<int> { return x }
    function show(f, v) {
        const r = f(v)
        return r === null ? "null" : typeof r + " " + r?.length + " " + JSON.stringify(r)
    }
    Component.onCompleted: {
        const values = {
            undefined: undefined, null: null, digits: "12", empty: "", number: 7.6, flag: true, date: new Date(5),
            point: Qt.point(1, 2), url: Qt.url("file:///a"), object: {}, like: { length: 2, 0: 5, 1: 6 },
            array: [1, "2", null, undefined], nested: [[1]], objects: [{}], set: new Set([1]), wrapped: new Number(3),
            typed: new Uint8Array([1, 2]), names, ints
        }
        for (const f of [whole, text, flags, days, addresses, objects, result])
            for (const key in values)
                console.log(f.name, key, show(f, values[key]))
        console.log(objects([top, null, 4])[0] === top, objects([top, null, 4]).length)
        Qt.quit()
    }
}
