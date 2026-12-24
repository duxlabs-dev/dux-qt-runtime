import QtQuick
import Quickshell._Window
import Quickshell.Sandbox

QtObject {
	property Sandbox allowed: Sandbox {
		objectName: "allowed"
		mounts: [
			{
				source: testWorkerDir,
				target: "/app"
			}
		]
		entry: "/app/shell.qml"
		layerSurfaces: true
		softwareRenderer: true
		memoryLimit: 256

		// Over the point the test clicks, and beside the pixels it reads.
		layerMark: Rectangle {
			required property bool keyboard
			required property bool atBottom
			required property QtObject window
			property bool stops: false

			objectName: "mark"
			x: 28
			y: 8
			width: 10
			height: 8
			color: keyboard ? "#ff0000" : "#ffffff"

			MouseArea {
				anchors.fill: parent
				enabled: parent.stops
				onClicked: allowed.running = false
			}
		}
	}

	property FloatingWindow embedding: FloatingWindow {
		objectName: "embedding"
		implicitWidth: 100
		implicitHeight: 100

		SandboxSurface {
			sandbox: allowed
			name: "embedded"
		}
	}

	property Sandbox refused: Sandbox {
		objectName: "refused"
		mounts: allowed.mounts
		entry: "/app/shell.qml"
		softwareRenderer: true
		memoryLimit: 256
	}
}
