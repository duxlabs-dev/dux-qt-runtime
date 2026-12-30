// What may be written to a list's length.
import QtQuick
Item {
    id: root
    property list<int> numbers
    property list<Item> items
    property list<Item> three: [Item {}, Item {}, Item {}]
    function tryNumbers(length) {
        numbers = [1, 2, 3]
        try { numbers.length = length } catch (e) { return String(e) }
        return numbers.length
    }
    function tryItems(length) {
        items = [three[0], three[1], three[2]]
        try { items.length = length } catch (e) { return String(e) }
        return items.length
    }
    Component.onCompleted: {
        const lengths = ["2", "", "x", -1, -0.5, 1.5, NaN, null, undefined, true, {}, [2], { valueOf: () => 1 }, 0]
        for (const length of lengths) {
            console.log(typeof length, String(length))
            console.log(" numbers", tryNumbers(length))
            console.log(" items", tryItems(length))
        }
        numbers = [1, 2, 3]
        try { numbers.length = { valueOf() { throw new Error("mine") } } } catch (e) { console.log(e) }
        Qt.quit()
    }
}
