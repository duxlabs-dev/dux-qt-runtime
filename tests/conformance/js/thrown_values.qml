import QtQuick

// What is thrown and caught by nobody is printed as text. Only an error's has its name.
Item {
    id: top
    property int step: 0
    signal go(var what)
    onGo: what => { throw what() }
    property var values: [
        () => null, () => undefined, () => "text", () => 5, () => true, () => ({ a: 1 }), () => [1, 2],
        () => Qt.point(1, 2), () => Qt.url("file:///a"), () => Qt.rgba(1, 0, 0, 1), () => ({ toString: () => "own" }),
        () => ({ name: "N", message: "m" }), () => new Error("e"), () => new TypeError("t"), () => new Error(),
        () => Object.assign(new Error("e"), { name: "Mine" }), () => Object.assign(new Error("e"), { name: "" }),
        () => Object.create(new Error("e"))
    ]
    Timer {
        interval: 1
        running: true
        repeat: true
        onTriggered: {
            if (top.step === top.values.length)
                return Qt.quit()
            const value = top.values[top.step++]
            console.log(value)
            top.go(value)
        }
    }
}
