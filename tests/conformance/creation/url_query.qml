// A query makes another document of the same file, as when a plugin is loaded again.
import QtQuick
Item {
    id: root
    function load(url) {
        const c = Qt.createComponent(url, Component.PreferSynchronous, root)
        if (c.status !== Component.Ready) {
            console.log(url, "failed", c.errorString().split("/").pop())
            return null
        }
        const o = c.createObject(root)
        console.log(url, c.url.toString().split("/").pop(), o.part.at, o.here, o.count)
        c.destroy()
        return o
    }
    Loader { id: loader; onStatusChanged: console.log("loader", source.toString().split("/").pop(), status === Loader.Ready) }
    Component.onCompleted: {
        const a = load("url_query/Thing.qml"), b = load("url_query/Thing.qml?revision=1")
        load("url_query/Thing.qml?revision=1#here")
        load("url_query/Gone.qml?revision=1")
        console.log(...[a, b].map(o => String(o).split("_").slice(0, 2).join("_")))
        loader.source = "url_query/Part.qml?a=1"
        loader.source = "url_query/Thing.qml?a=1"
        loader.source = "url_query/Thing.qml?a=2"
        console.log(Qt.resolvedUrl("a/../b.qml?x=/c/../d").toString().split("/creation/").pop())
        Qt.quit()
    }
}
