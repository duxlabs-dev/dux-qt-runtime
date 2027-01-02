import QtQml

Base {
    id: root
    property var value: "derived"
    function title() { return "derived" }
    function titles() { return [1, 2, 3].map(() => { const own = root.title; return typeof own + root.ownTitle() }) }
}
