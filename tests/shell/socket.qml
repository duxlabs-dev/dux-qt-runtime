// A connection of a server is destroyed at its end here, and with the server on Quickshell. So nothing asks for that.
import QtQuick
import Quickshell
import Quickshell.Io

ShellRoot {
    id: root
    property int at: -1
    readonly property string dir: Quickshell.env("XDG_RUNTIME_DIR")
    function say(...a) { console.log(a.map(x => typeof x === "string" ? x.replace(root.dir, "DIR") : String(x)).join(" ")) }

    component S: Socket {
        property string name
        onConnectionStateChanged: root.say(name, "state", connected)
        onError: e => root.say(name, "error", e, connected)
        onPathChanged: root.say(name, "path", path)
        parser: SplitParser { onRead: d => root.say(name, "read", JSON.stringify(d.slice(0, 40))) }
    }
    SocketServer {
        id: server
        active: true
        path: root.dir + "/a.sock"
        onActiveStatusChanged: root.say("server active", active)
        onPathChanged: root.say("server path", path)
        handler: Socket {
            id: peer
            onConnectionStateChanged: root.say("peer state", connected)
            onError: e => root.say("peer error", e, connected)
            parser: SplitParser { onRead: d => {
                root.say("peer read", JSON.stringify(d.slice(0, 40)))
                if (d === "bye") { peer.write("half"); peer.connected = false; root.say("peer after", peer.connected) }
                else peer.write("re:" + d + "\n")
            } }

        }
    }
    S { id: a; name: "a"; path: root.dir + "/a.sock" }
    S { id: b; name: "b"; path: root.dir + "/none.sock"; connected: true }
    S { id: c; name: "c"; connected: true }
    S { id: big; name: "big"; path: root.dir + "/a.sock"; parser: SplitParser { onRead: d => root.say("big read", d.length) } }
    SocketServer { id: idle; path: root.dir + "/idle.sock"; active: false; handler: Socket {} }
    SocketServer { id: bad; path: "/no/such/dir/x.sock"; active: true; handler: Socket {} onActiveStatusChanged: root.say("bad active", active) }
    SocketServer { id: odd; path: root.dir + "/odd.sock"; active: true; handler: QtObject {} }

    Timer {
        interval: 400; running: true; repeat: true
        onTriggered: {
            root.at++
            const s = [
                () => { say(server.active, bad.active, idle.active); a.connected = true; say("after", a.connected); a.write("early\n") },
                () => { a.write("one\n\ntwo\nthr"); a.write("ee\n"); a.flush() },
                () => { a.connected = false; say("after off", a.connected) },
                () => { a.connected = true },
                () => { a.path = root.dir + "/other.sock"; say(a.path); a.write("bye\n") },
                () => { say(a.connected); b.path = root.dir + "/a.sock"; say("b", b.connected) },
                () => { b.connected = true },
                () => { b.connected = false; b.connected = false },
                () => { c.path = root.dir + "/a.sock" },
                () => { c.connected = false; say("c", c.connected) },
                () => { big.connected = true; big.write("x".repeat(3000000) + "\n") },
                () => {},
                () => { big.connected = false },
                () => { server.path = root.dir + "/b.sock"; say(server.active) },
                () => { server.active = false; say("server", server.active) },
                () => { server.active = true; say("server", server.active) },
                () => { a.path = root.dir + "/b.sock"; a.connected = true },
                () => { server.active = false },
                () => { b.path = root.dir + "/odd.sock"; b.connected = false; b.connected = true },
                () => {},
                () => { idle.active = true; say("idle", idle.active); idle.active = false },
                () => Qt.quit(),
            ][root.at]
            say("--", root.at)
            try { s() } catch (e) { say("threw", e) }
        }
    }
}
