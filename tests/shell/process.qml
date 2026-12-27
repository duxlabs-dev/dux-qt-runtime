import QtQuick
import Quickshell
import Quickshell.Io

ShellRoot {
    id: root
    property var steps: []
    property int at: -1

    function say(...a) { console.log(a.map(x => typeof x === "string" ? x : String(x)).join(" ")) }

    component P: Process {
        id: p
        property string name
        onRunningChanged: root.say(name, "running", running, processId === null ? "null" : processId > 0)
        onProcessIdChanged: root.say(name, "pid", processId === null ? "null" : processId === undefined ? "undef" : processId > 0, running)
        onStarted: root.say(name, "started", running, processId > 0)
        onExited: (code, status) => root.say(name, "exited", code, status, running, processId === null)
        onCommandChanged: root.say(name, "command")
        onWorkingDirectoryChanged: root.say(name, "dir", workingDirectory)
    }

    component Lines: SplitParser { property string name; onRead: d => root.say(name, "read", JSON.stringify(d)) }
    component All: StdioCollector { property string name; onTextChanged: root.say(name, "text", JSON.stringify(text)); onStreamFinished: root.say(name, "finished", JSON.stringify(text)) }

    P { id: plain; name: "plain"; command: ["sh", "-c", "printf 'a\\n\\nb\\n\\n\\nc\\nlast'; echo err >&2; exit 3"]
        stdout: Lines { name: "plain.out" } stderr: All { name: "plain.err" } }
    P { id: missing; name: "missing"; command: ["/no/such/thing", "a b", "\"q\""]; stdout: All { name: "missing.out" } }
    P { id: none; name: "none" }
    P { id: killed; name: "killed"; command: ["sleep", "30"] }
    P { id: twice; name: "twice"; command: ["sleep", "30"]; stdout: All { name: "twice.out" } }
    P { id: again; name: "again"; command: ["echo", "one"]; stdout: All { name: "again.out" }
        onExited: if (command[1] === "one") { command = ["echo", "two"]; running = true } }
    P { id: cat; name: "cat"; command: ["cat"]; stdinEnabled: true; stdout: Lines { name: "cat.out"; splitMarker: "" }
        onStarted: { write("hello\n"); stdinEnabled = false } }
    P { id: soon; name: "soon"; stdout: All { name: "soon.out"; waitForEnd: false } }
    P { id: sig; name: "sig"; command: ["sh", "-c", "trap 'echo got; exit 0' USR1; echo up; while :; do sleep .05; done"]; stdout: Lines { name: "sig.out"; onRead: d => { if (d === "up") sig.signal(10) } } }
    P { id: file; name: "file"; command: ["file:///bin/echo", "f"]; stdout: All { name: "file.out" } }
    P { id: ex; name: "ex"; command: ["sleep", "30"]; stdout: All { name: "ex.out" } }
    P { id: bound; name: "bound"; running: root.at === 14; command: ["true"] }
    P { id: twomark; name: "twomark"; command: ["printf", "a::::b::c"]; stdout: Lines { name: "twomark.out"; splitMarker: "::" } }
    P { id: rebind; name: "rebind"; command: ["sleep", "30"] }
    P { id: held; name: "held"; command: ["sh", "-c", "sleep 1 & echo x"]; stdout: All { name: "held.out" } }

    Timer {
        interval: 700; running: true; repeat: true
        onTriggered: {
            root.at++
            const s = [
                () => { plain.running = true; say("after", plain.running, plain.processId === null) },
                () => { missing.running = true; say("after", missing.running) },
                () => { none.running = true; say("after", none.running); none.command = ["true"]; say("after command", none.running) },
                () => { killed.running = true },
                () => { killed.running = false; say("after stop", killed.running, killed.processId > 0) },
                () => { twice.running = true },
                () => { twice.running = false; twice.running = true; say("after both", twice.running) },
                () => { twice.running = false; twice.running = false },
                () => { again.running = true },
                () => { cat.running = true },
                () => { soon.exec(["echo", "hi"]) ; say("exec", soon.running, soon.command) },
                () => { soon.exec({ command: ["sh", "-c", "echo $V; pwd"], environment: { V: "v" }, workingDirectory: "/usr" }) },
                () => { sig.running = true },
                () => { file.running = true },
                () => {},
                () => { say("bound", bound.running); twomark.running = true },
                () => { ex.running = true },
                () => { ex.exec(["echo", "next"]); say("exec2", ex.running) },
                () => { none.exec([]) },
                () => { say("dead", none.running, none.processId, soon.workingDirectory, plain.workingDirectory !== ""); none.write("x"); none.signal(9); held.running = true },
                () => {},
                () => { rebind.running = Qt.binding(() => root.at < 23) },
                () => {},
                () => {},
                () => {},
                () => { say("rebind", rebind.running); none.startDetached(); Quickshell.execDetached(["/no/such"]); },
                () => Qt.quit(),
            ][root.at]
            say("--", root.at)
            try { s() } catch (e) { say("threw", e) }
        }
    }
}
