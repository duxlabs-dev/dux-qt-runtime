import QtQuick
import Quickshell
import Quickshell.Sandbox

// Shows the window of a process that has no files, no network and no desktop.
FloatingWindow {
    id: window

    title: "Sandbox"
    implicitWidth: 320
    implicitHeight: 120
    color: "#18191c"

    Sandbox {
        id: sandbox

        entry: Quickshell.shellPath("worker/shell.qml")
        context: ({ color: "#3b82f6" })
        running: true

        // All it can ask for. What it says is not to be trusted.
        onRequest: request => {
            if (request.name === "title" && typeof request.args?.text === "string") {
                window.title = request.args.text.slice(0, 40);
                request.reply(true);
            }
        }
    }

    SandboxSurface {
        anchors.centerIn: parent
        sandbox: sandbox
        name: "button"
    }

    Text {
        anchors.centerIn: parent
        visible: text !== ""
        text: sandbox.available ? sandbox.error : sandbox.unavailableReason
        color: "#f4f4f4"
    }
}
