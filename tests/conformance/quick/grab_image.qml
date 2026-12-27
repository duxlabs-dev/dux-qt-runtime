import QtQuick

Window {
    id: w
    visible: true; width: 100; height: 100
    property var kept
    Rectangle { id: r; width: 20; height: 10; color: "red" }
    Rectangle { id: hidden; visible: false; width: 20; height: 10 }
    Item { id: empty }
    Item { id: small; width: 0.6; height: 4 }
    Item { id: half; width: 10.5; height: 7.2 }
    Item { id: home }
    Component { id: box; Rectangle { width: 5; height: 5 } }
    component Show: Image { property string name; onStatusChanged: console.log(name, status, sourceSize.width, sourceSize.height, implicitWidth) }
    Show { id: plain; name: "plain" }
    Show { id: big; name: "big" }
    Show { id: round; name: "round" }
    Show { id: odd; name: "odd" }
    Show { id: sized; name: "sized"; sourceSize: Qt.size(5, 5) }
    Show { id: late; name: "late" }
    Show { id: bogus; name: "bogus" }
    function go(name, f) { try { console.log(name, f()) } catch (e) { console.log(name, "threw", e.message) } }
    function number(url) { return Number(url.toString().slice("itemgrabber:#".length)) }
    Timer { interval: 60; running: true; onTriggered: first() }
    function first() {
        go("no arguments", () => r.grabToImage())
        go("bad callback", () => r.grabToImage(5))
        go("empty", () => empty.grabToImage(g => console.log("empty done")))
        go("empty with a size", () => empty.grabToImage(g => console.log("empty done"), Qt.size(5, 5)))
        go("small", () => small.grabToImage(g => console.log("small done")))
        go("nowhere", () => box.createObject(null).grabToImage(g => console.log("nowhere done")))
        go("hidden", () => hidden.grabToImage(g => console.log("hidden done")))
        go("half", () => half.grabToImage(g => { console.log("half done"); round.source = g.url }))
        go("no width", () => r.grabToImage(g => { console.log("no width done"); odd.source = g.url }, Qt.size(0, 5)))
        const gone = box.createObject(home), out = box.createObject(home)
        go("gone", () => gone.grabToImage(g => console.log("gone done"))); gone.destroy()
        go("out", () => out.grabToImage(g => console.log("out done"))); out.parent = null
        go("plain", () => r.grabToImage(g => {
            console.log("plain done", typeof g, typeof g.url, typeof g.saveToFile, !!g.image)
            for (const f of ["/tmp/dux-grab.png", "file:///tmp/dux-grab.png", Qt.url("file:///tmp/dux-grab.png"), "/nonexistent/a.png", "/tmp/dux-grab", "/tmp/dux-grab.nope"]) console.log(f, g.saveToFile(f))
            w.kept = g; plain.source = g.url; sized.source = g.url
        }))
        go("big", () => r.grabToImage(g => { console.log("big done", r.width, number(g.url) - number(w.kept.url)); big.source = g.url; again.start() }, Qt.size(60, 40)))
        r.width = 30
        Qt.callLater(() => console.log("later"))
        console.log("asked")
    }
    Timer { id: again; interval: 60; onTriggered: {
        const url = w.kept.url
        w.kept = null; gc()
        late.source = url
        bogus.source = "itemgrabber:#999999"
        fin.start()
    } }
    Timer { id: fin; interval: 10; repeat: true; onTriggered: { if (late.status !== Image.Ready || bogus.status !== Image.Error) return; stop(); w.visible = false; go("no window", () => r.grabToImage(g => console.log("no window done"))); Qt.quit() } }
}
