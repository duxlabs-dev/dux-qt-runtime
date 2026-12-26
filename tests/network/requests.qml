import QtQuick

Item {
    id: root
    property int seconds: 20
    property int ok: 0
    property int bad: 0
    property bool saved: false
    property bool closed: false
    property int count: 400

    Component {
        id: sender
        Item {
            Component.onDestruction: root.closed = true
            Component.onCompleted: {
                const receiver = root
                const x = new XMLHttpRequest()
                x.onreadystatechange = () => {
                    if (x.readyState === 4) {
                        console.log("callback after close", x.status)
                        receiver.saved = receiver.closed && x.status === 200
                    }
                }
                x.open("POST", "BASE/closed")
                x.send("y".repeat(200000))
            }
        }
    }

    Component.onCompleted: {
        if (count === 400)
            sender.createObject(root).destroy()
        else
            saved = true
        for (let i = 0; i < count; i++) {
            const x = new XMLHttpRequest()
            x.onreadystatechange = () => {
                if (x.readyState === 4) {
                    if (x.status === 200) root.ok++
                    else root.bad++
                }
            }
            x.open("GET", "BASE/" + i)
            x.send()
        }
    }
    property bool done: ok + bad === count && saved
    onDoneChanged: if (done) console.log("ok", ok, "failed", bad)
}
