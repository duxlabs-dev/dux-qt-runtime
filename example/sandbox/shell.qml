// A bar with one widget that runs in a sandbox.
//
//   dux-qt-runtime -p example/sandbox/shell.qml
//
// The worker under worker/ has no access to the session. It draws a pill, and asks the shell
// for the one thing it is allowed: to have a line of text shown.
import QtQuick
import Quickshell
import Quickshell.Sandbox

ShellRoot {
	PanelWindow {
		anchors {
			top: true
			left: true
			right: true
		}

		implicitHeight: 36
		color: "#1e1e2e"

		Text {
			anchors.left: parent.left
			anchors.leftMargin: 12
			anchors.verticalCenter: parent.verticalCenter
			color: "#cdd6f4"
			textFormat: Text.PlainText
			text: sandbox.available ? status.text : "No sandbox: " + sandbox.unavailableReason
		}

		Text {
			id: status
			visible: false
			text: sandbox.ready ? "worker ready" : sandbox.error || "starting"
		}

		Sandbox {
			id: sandbox
			entry: Quickshell.shellPath("worker/shell.qml")
			context: ({
				accent: "#89b4fa",
				text: "#1e1e2e"
			})
			running: available

			onRequest: request => {
				if (request.name !== "say") {
					request.fail("not allowed");
					return;
				}

				// The arguments come from untrusted code.
				status.text = String(request.args?.text ?? "").slice(0, 80);
				request.reply();
			}
		}

		SandboxSurface {
			anchors.right: parent.right
			anchors.rightMargin: 12
			anchors.verticalCenter: parent.verticalCenter
			sandbox: sandbox
			name: "pill"
		}
	}
}
