import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Sandbox

ShellRoot {
	id: root

	function report(name, data) {
		SandboxHost.send(name, data);
	}

	Component.onCompleted: {
		report("loaded", null);
		if (SandboxHost.context.asks)
			ask("first", null);
	}

	function ask(name, args) {
		SandboxHost.call(name, args, (result, error) => report("called", {
			result: result ?? null,
			error: error ?? null
		}));
	}

	Component {
		id: runner

		Process {
			id: process

			required property string tag
			property string input: ""
			property bool early: false
			property int pieces: 1
			property bool keepOpen: false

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

				if (input !== "" && !early) {
					for (let i = 0; i < pieces; i++)
						write(input);
					stdinEnabled = keepOpen;
				}
			}

			onExited: (exitCode, exitStatus) => root.report("exited", {
				tag: tag,
				exitCode: exitCode,
				crashed: exitStatus !== 0,
				stdout: out.text.slice(0, 3000000),
				length: out.text.length,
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
					early: data.early ?? false,
					pieces: data.pieces ?? 1,
					keepOpen: data.keepOpen ?? false,
					running: true
				});

				if (data.early) {
					root.live[data.tag].write(data.input);
					root.live[data.tag].stdinEnabled = false;
				}
			} else if (name === "stall") {
				const end = Date.now() + data.ms;
				while (Date.now() < end) {}
			} else if (name === "feed") {
				const text = "x".repeat(1000000);
				for (let i = 0; i < data.megabytes; i++)
					root.live[data.tag].write(text);
				root.report("fed", null);
			} else if (name === "print") {
				for (let i = 0; i < data.times; i++)
					console.info(data.text);
				root.report("printed", null);
			} else if (name === "replace") {
				root.live[data.tag].exec(data.command);
			} else if (name === "reload") {
				Quickshell.reload(true);
			} else if (name === "stop") {
				root.live[data.tag].running = false;
			} else if (name === "signal") {
				root.live[data.tag].signal(data.signal);
			} else if (name === "drop") {
				root.live[data.tag].destroy();
			} else if (name === "call") {
				root.ask(data.name, data.args);
			} else if (name === "detach") {
				Quickshell.execDetached(data.command);
			}
		}
	}
}
