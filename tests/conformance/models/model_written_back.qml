import QtQuick
import QtQuick.Controls.Basic

// A model that is an array is a copy, and what a script does to it goes back to the view. A binding stays.
Item {
    id: root
    width: 100
    height: 100
    property var source: [1, 2]
    property int n: 4
    property list<int> numbers: [n, 2]

    Repeater { id: plain; model: [1, 2]; Item {} }
    Repeater { id: bound; model: root.source; Item {} }
    ListView { id: list; model: [{ x: 1 }, { x: 2 }]; delegate: Item {} }
    ComboBox { id: combo; model: ["a", "b"]; font.family: "Google Sans Flex"; font.pixelSize: 15 }

    Component.onCompleted: {
        plain.model.push(3)
        console.log(plain.count, JSON.stringify(plain.model))
        plain.model.sort((a, b) => b - a)
        console.log(plain.model.splice(0, 1), plain.count, plain.model)
        plain.model[0] = 7
        plain.model.length = 1
        console.log(plain.count, plain.model)
        bound.model.push(9)
        console.log(source.length, bound.count)
        source = [5]
        console.log(bound.count)
        source.push(6)
        console.log(bound.count, bound.model.length)
        list.model[0].x = 5
        list.model.push({ x: 3 })
        console.log(list.count, JSON.stringify(list.model))
        combo.model.push("z")
        console.log(combo.count, combo.model)
        numbers.push(3)
        console.log(numbers)
        n = 5
        console.log(numbers)
        Qt.quit()
    }
}
