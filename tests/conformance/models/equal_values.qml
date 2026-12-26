import QtQuick

// What a view takes for an equal model.
Item {
    id: root

    Repeater { id: repeater; delegate: Item {} }
    Item { id: item }
    ListModel { id: one; ListElement { n: 1 } }
    ListModel { id: two; ListElement { n: 1 } }

    function same(what, a, b) {
        repeater.model = a
        let told = false
        const heard = () => { told = true }
        repeater.modelChanged.connect(heard)
        repeater.model = b
        repeater.modelChanged.disconnect(heard)
        console.log(what, !told)
    }

    Component.onCompleted: {
        const values = {
            "1 1.0": [1, 1.0], "1.5 1.5": [1.5, 1.5], "1.5 1": [1.5, 1],
            "true 1": [true, 1], "true 'true'": [true, "true"], "true true": [true, true], "false 0": [false, 0], "false ''": [false, ""],
            "null undefined": [null, undefined], "undefined undefined": [undefined, undefined], "null null": [null, null],
            "null ''": [null, ""], "null 0": [null, 0], "undefined ''": [undefined, ""], "0 ''": [0, ""], "0 -0": [0, -0],
            "NaN NaN": [NaN, NaN], "'a' 'b'": ["a", "b"], "'a' 'A'": ["a", "A"], "'a' ['a']": ["a", ["a"]],
            "[] []": [[], []], "[] {}": [[], {}], "{} {}": [{}, {}], "[1] [1, undefined]": [[1], [1, undefined]],
            "order": [{ a: 1, b: 2 }, { b: 2, a: 1 }], "undefined key": [{ a: 1 }, { a: 1, b: undefined }], "null key": [{ a: null }, { a: undefined }],
            "date": [new Date(5), new Date(5)], "dates": [new Date(5), new Date(6)], "date text": [new Date(5), new Date(5).toString()],
            "point": [Qt.point(1, 2), Qt.point(1, 2)], "points": [Qt.point(1, 2), Qt.point(1, 3)], "rect": [Qt.rect(1, 2, 3, 4), Qt.rect(1, 2, 3, 4)],
            "color": [Qt.rgba(1, 0, 0, 1), Qt.rgba(1, 0, 0, 1)], "color text": [Qt.rgba(1, 0, 0, 1), "#ff0000"],
            "url": [Qt.resolvedUrl("a"), Qt.resolvedUrl("a")], "url text": [Qt.resolvedUrl("a"), String(Qt.resolvedUrl("a"))],
            "object": [item, item], "objects": [item, root], "object null": [item, null],
            "function": [same, same], "deep": [[[1, { a: [2] }]], [[1, { a: [2] }]]], "deeper": [[[1, { a: [2] }]], [[1, { a: [3] }]]]
        }
        for (const k in values)
            same(k, [values[k][0]], [values[k][1]])
        console.log("==")
        const array = [1, 2]
        same("same array", array, array)
        array.push(3)
        same("array that grew", array, array)
        same("3 3", 3, 3)
        same("3 [3]", 3, [3])
        same("text", "ab", "ab")
        same("null undefined", null, undefined)
        same("undefined undefined", undefined, undefined)
        same("0 undefined", 0, undefined)
        same("model", one, one)
        same("models", one, two)
        same("model null", one, null)
        same("object", item, item)
        same("object in list", item, [item])
        same("plain object", { a: 1 }, { a: 1 })
        same("empty", [], [])
        same("empty 0", [], 0)
        Qt.quit()
    }
}
