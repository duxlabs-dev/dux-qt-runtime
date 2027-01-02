import QtQml

QtObject {
    id: base

    property var value: "base"
    property string title: "base"

    function url() { return Qt.resolvedUrl("here") }
    function maker() { return () => Qt.resolvedUrl("made") }
    function run(f) { return f() }
    function throws(n: int): int { throw new Error("thrown " + n) }
    function ownValue() { return base.value }
    function ownTitle() { return base.title }
    function twice(n: int): int { return n * 2 }
    function text(s: string): string { return s + "!" }
    function truth(v: var): bool { return v }
    function number(v: var): real { return v }
    function object(v: var): QtObject { return v }
    function same(o: QtObject): QtObject { return o }
    function order(a: int, b: int): int { return a - b }
    function count(a: int): int { return arguments.length }
    function nothing(a: int): void {}
    function something(a: int): void { return a }
}
