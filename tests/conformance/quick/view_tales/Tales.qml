import QtQuick

Window {
    id: win
    width: 100
    height: 100
    visible: true
    required property Component view
    required property var acts
    required property var tales
    property var all: []
    property var pos: ({})
    property bool stepped: false

    Component.onCompleted: {
        for (const t of tales) {
            pos[t] = 0
            const p = { t }
            const q = t.replace("zero,", "")
            if (q !== t) p.width = p.height = 0
            if (q[0] === "=") p.currentIndex = Number(q.slice(1).split(",")[0])
            all.push(view.createObject(contentItem, p))
        }
    }

    function next() {
        let more = false
        for (const v of all) {
            const steps = v.t.split(",").filter(s => s && s[0] !== "=")
            while (pos[v.t] < steps.length) {
                more = true
                const s = steps[pos[v.t]++].split(" ")
                if (s[0] === "wait") break
                acts[s[0]](v, Number(s[1]), Number(s[2]))
            }
        }
        return more
    }

    onFrameSwapped: if (stepped) { stepped = false; pause.start() }
    Timer {
        id: pause
        interval: 60
        running: true
        onTriggered: {
            if (win.next()) {
                win.stepped = true
                win.update()
                return
            }
            for (const v of win.all)
                console.log(v.t + ":" + v.log + " = " + v.currentIndex + "/" + v.count + " " + (v.currentItem ? "item " : "none ") + v.contentY)
            Qt.quit()
        }
    }
}
