import QtQuick
import Quickshell.Sandbox

Window {
	id: root
	width: 300
	height: 200
	visible: true
	color: "#0000ff"

	property var held: null

	Sandbox {
		id: sandbox
		objectName: "sandbox"
		mounts: [
			{
				source: testWorkerDir,
				target: "/app"
			}
		]
		entry: "/app/shell.qml"
		readPaths: testReadPaths
		writePaths: testWritePaths
		memoryLimit: 256
		context: ({
			color: "#ff0000"
		})

		onRequest: request => {
			if (request.name === "echo") {
				request.reply(request.args);
			} else if (request.name === "later") {
				request.hold();
				root.held = request;
				answer.start();
			} else if (request.name === "keep") {
				request.hold();
			} else if (request.name === "large") {
				request.reply("x".repeat(5000000));
			} else if (request.name === "denied") {
				request.fail("not allowed");
			}
		}
	}

	Sandbox {
		objectName: "relay"
		mounts: sandbox.mounts
		entry: "/app/relay.qml"
		hostProcesses: true
		ipcTargets: true
		reservedIpcTargets: ["kept"]
		softwareRenderer: true
		memoryLimit: 256

		property string askedFrom: ""

		onRequest: request => {
			if (request.name !== "process")
				return;
			const command = request.args.command;
			askedFrom = request.args.files.join(" ");
			if (command[1] === "refused")
				return;
			if (command[1] === "held") {
				request.hold();
				root.held = request;
				start.start();
				return;
			}
			if (command[0] === "swapped") {
				request.spawn({
					command: ["echo", "the shell chose this"]
				});
				return;
			}
			request.spawn({
				command: command,
				environment: testRelayEnvironment,
				files: testFiles,
				input: command[1] !== "-",
				timeout: command[0] === "sleep" ? 300 : command[3] === "short" ? 500 : 0,
				detached: request.args.detached === true,
				tracked: command[3] === "tracked" || command[3] === "short"
			});
		}
	}

	Sandbox {
		objectName: "net"
		mounts: sandbox.mounts
		entry: "/app/net.qml"
		readPaths: testReadPaths
		networkHosts: ["listed.invalid"]
		softwareRenderer: true
		memoryLimit: 256
	}

	Sandbox {
		id: fields
		objectName: "fields"
		mounts: sandbox.mounts
		entry: "/app/fields.qml"
		softwareRenderer: true
		memoryLimit: 256

		property var copied: []

		onClipboardCopied: text => copied = copied.concat(text)
	}

	Timer {
		id: answer
		interval: 20
		onTriggered: root.held.reply("late")
	}

	Timer {
		id: start
		interval: 100
		onTriggered: root.held?.spawn({
			command: ["cat"]
		})
	}

	SandboxSurface {
		objectName: "surface"
		x: 20
		y: 30
		sandbox: sandbox
		name: "main"
	}

	SandboxSurface {
		objectName: "fieldsSurface"
		x: 20
		y: 130
		sandbox: fields
		name: "fields"
	}

	SandboxSurface {
		objectName: "second"
		x: 200
		y: 150
		sandbox: sandbox
		name: "second"
	}
}
