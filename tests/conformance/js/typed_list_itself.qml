import QtQuick
Item {
    property list<int> ints: [3, 1, 2]
    property list<string> strs: ["a", "b"]
    property list<Item> items: [Item {}]
    function wants(n: int) {}
    Component.onCompleted: {
        console.log(JSON.stringify(Object.getOwnPropertyNames(ints)), JSON.stringify(Object.keys(ints)), JSON.stringify(Reflect.ownKeys(ints)))
        console.log(JSON.stringify(Object.getOwnPropertyNames(items)), JSON.stringify(Reflect.ownKeys(items)))
        console.log(typeof ints.valueOf(), ints.valueOf(), typeof strs.valueOf(), typeof items.valueOf())
        console.log(ints + 1, `${ints}`, ints == "3,1,2", ints * 2, ints.valueOf() === ints)
        const u = Qt.url("3.5");
        console.log(+u, u * 2, Number(u), Qt.point(u, u).x)
        try { width = ints } catch (e) { console.log(e.message) }
        try { z = strs } catch (e) { console.log(e.message) }
        Qt.quit()
    }
}
