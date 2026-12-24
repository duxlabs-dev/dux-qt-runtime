import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Sandbox

ShellRoot {
	id: root

	function report(name, data) {
		SandboxHost.send(name, data);
	}

	Component {
		id: runner

		Process {
			id: process

			required property string tag
			property string input: ""

			stdinEnabled: input !== ""
			stdout: StdioCollector {
				id: out
			}
			stderr: StdioCollector {
				id: err
			}

			onStarted: {
				root.report("started", {
					tag: tag,
					pid: processId
				});

				if (input !== "") {
					write(input);
					stdinEnabled = false;
				}
			}

			onExited: (exitCode, exitStatus) => root.report("exited", {
				tag: tag,
				exitCode: exitCode,
				crashed: exitStatus !== 0,
				stdout: out.text,
				stderr: err.text
			})

			onRunningChanged: {
				if (!running)
					root.report("stopped", {
						tag: tag
					});
			}
		}
	}

	property var live: ({})

	IpcHandler {
		target: "relayed"

		function ping(text: string, times: int): void {
			root.report("pinged", {
				text: text,
				times: times
			});
		}
	}

	IpcHandler {
		id: kept

		target: "kept"

		function ping(): void {}
	}

	Connections {
		target: SandboxHost

		function onMessage(name, data) {
			if (name === "ipc") {
				kept.enabled = data.enabled;
			} else if (name === "run") {
				root.live[data.tag] = runner.createObject(root, {
					tag: data.tag,
					command: data.command,
					input: data.input ?? "",
					environment: data.environment ?? ({}),
					running: true
				});
			} else if (name === "stop") {
				root.live[data.tag].running = false;
			} else if (name === "drop") {
				root.live[data.tag].destroy();
			} else if (name === "detach") {
				Quickshell.execDetached(data.command);
			}
		}
	}
}
