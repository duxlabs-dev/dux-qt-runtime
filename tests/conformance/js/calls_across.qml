import QtQuick
import "calls_across"
import "calls_across/library.js" as Library

QtObject {
    id: root

    property var other: Derived {}

    property rect place
    function code(s: string, n: int): int { return s.charCodeAt(0) }
    function left(n: int, r: var): int { return r.x }

    function here() { return Qt.resolvedUrl("here") }
    function attempt(f) {
        try { console.log(f()) } catch (e) { console.log(e.message, e.lineNumber, e.fileName) }
    }

    Component.onCompleted: {
        // The first call of a function can take another way than the later ones.
        for (let i = 0; i < 2; i++) {
            console.log(other.url(), other.maker()(), other.run(here), other.run(() => Qt.resolvedUrl("there")))
            console.log(Library.url(), Library.run(here), Library.maker()())
            attempt(() => other.throws(i))
            attempt(() => other.run(() => other.throws(i)))
            console.log(other.ownValue(), other.value, other.titles(), here())
            attempt(() => [other.twice(2.7), other.twice("4"), other.twice(undefined), other.twice(), other.twice(1, 2), other.twice(3e9)])
            attempt(() => [other.text(5), other.text(null), other.truth(""), other.truth([]), other.number("2.5")])
            attempt(() => [other.object(root) === root, other.object(3), other.object(null), other.same(root) === root])
            console.log([3, 1, 2].sort(other.order), [1, 2].map(other.twice), other.count(1), other.count(1, 2))
            console.log(other.nothing(i), other.something(i))
            const half = String.fromCharCode(0xd800)
            place.x = 1
            console.log(code(half, 1), code(half, "1"), left({ valueOf() { place.x = 9; return 0 } }, place),
                        left({ valueOf() { place.x = 7; return 0 } }, place, 1))
        }
        Qt.quit()
    }
}
