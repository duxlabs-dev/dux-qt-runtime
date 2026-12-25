import QtQuick
import Quickshell
import Quickshell.Sandbox

ShellRoot {
	SandboxWindow {
		name: "fields"
		implicitWidth: 120
		implicitHeight: 60

		TextInput {
			width: 120
			height: 20
			text: "first field"
		}

		TextInput {
			y: 20
			width: 120
			height: 20
			onTextChanged: SandboxHost.send("second", {
				text: text
			})
		}

		MouseArea {
			id: button

			property string copies: ""

			y: 40
			width: 120
			height: 20
			onClicked: Quickshell.clipboardText = copies
		}
	}

	Connections {
		target: SandboxHost

		function onMessage(name, data) {
			if (name === "read") {
				SandboxHost.send("clipboard", {
					text: Quickshell.clipboardText
				});
			} else if (name === "copy") {
				Quickshell.clipboardText = data.text;
				SandboxHost.send("copied");
			} else if (name === "copyOnClick") {
				button.copies = data.text;
				SandboxHost.send("ready");
			}
		}
	}
}
