//@ pragma RenderControl
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Sandbox

ShellRoot {
	id: root

	function fetch(url) {
		const request = new XMLHttpRequest();
		request.onreadystatechange = () => {
			if (request.readyState !== XMLHttpRequest.DONE)
				return;
			SandboxHost.send("fetched", {
				status: request.status
			});
		};
		request.open("GET", url);
		request.send();
	}

	Process {
		id: probe
		stdout: StdioCollector {
			onStreamFinished: SandboxHost.send("probed", {
				output: text
			})
		}
	}

	SandboxWindow {
		id: animated
		name: "animated"
		visible: false
		implicitWidth: 20
		implicitHeight: 20

		FrameAnimation {
			property var gaps: []
			property real last: 0

			running: animated.visible
			onTriggered: {
				const now = Date.now();
				if (last)
					gaps.push(now - last);
				last = now;
				if (gaps.length < 41)
					return;
				animated.visible = false;
				SandboxHost.send("animated", {
					renderControl: Quickshell.renderControl,
					gap: gaps.sort((a, b) => a - b)[10]
				});
			}
		}
	}

	Connections {
		target: SandboxHost

		function onMessage(name, data) {
			if (name === "fetch") {
				root.fetch(data.url);
			} else if (name === "animate") {
				animated.visible = true;
			} else if (name === "probe") {
				probe.command = ["sh", "-c", data.script];
				probe.running = true;
			}
		}
	}
}
