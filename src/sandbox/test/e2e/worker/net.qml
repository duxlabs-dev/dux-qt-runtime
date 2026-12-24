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

	Connections {
		target: SandboxHost

		function onMessage(name, data) {
			if (name === "fetch") {
				root.fetch(data.url);
			} else if (name === "probe") {
				probe.command = ["sh", "-c", data.script];
				probe.running = true;
			}
		}
	}
}
