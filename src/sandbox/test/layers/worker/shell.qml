import QtQml
import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Sandbox

ShellRoot {
	id: root

	property int keyboard: WlrKeyboardFocus.Exclusive

	property bool menuOnClick: false

	property bool animate: false

	function report(window, name) {
		SandboxHost.send("size", {
			name: name,
			width: window.width,
			height: window.height
		});
	}

	PanelWindow {
		id: bar

		visible: false
		implicitHeight: 40
		exclusiveZone: 40
		color: "#00ff00"
		WlrLayershell.namespace: "test:bar"

		anchors {
			top: true
			left: true
			right: true
		}

		onWidthChanged: root.report(bar, "bar")
		onHeightChanged: root.report(bar, "bar")

		Rectangle {
			width: 10
			height: 10

			ColorAnimation on color {
				running: root.animate
				from: "#00ff00"
				to: "#ff0000"
				loops: Animation.Infinite
			}
		}

		MouseArea {
			anchors.fill: parent
			onPressed: menu.visible = root.menuOnClick
			onClicked: mouse => SandboxHost.send("clicked", {
				name: "bar",
				x: mouse.x,
				y: mouse.y
			})
		}

		PopupWindow {
			id: menu

			grabFocus: root.menuOnClick
			anchor.window: bar
			anchor.rect.x: 20
			anchor.rect.y: bar.height
			implicitWidth: 80
			implicitHeight: 50
			color: "#ffff00"
		}

		PopupWindow {
			id: far

			anchor.window: bar
			anchor.rect.x: 5000
			anchor.rect.y: 5000
			implicitWidth: 40
			implicitHeight: 30
			color: "#00ffff"
		}
	}

	PanelWindow {
		id: card

		visible: false
		implicitWidth: 120
		implicitHeight: 60
		exclusionMode: ExclusionMode.Ignore
		color: "#ff00ff"
		WlrLayershell.layer: WlrLayer.Overlay
		WlrLayershell.keyboardFocus: root.keyboard
		WlrLayershell.namespace: "not a namespace!"

		anchors {
			bottom: true
			right: true
		}

		margins {
			bottom: 10
			right: 20
		}

		mask: Region {
			width: 60
			height: 60
		}

		onWidthChanged: root.report(card, "card")
		onHeightChanged: root.report(card, "card")
	}

	FloatingWindow {
		id: floater

		visible: false
		title: "Floater"
		implicitWidth: 200
		implicitHeight: 120
		minimumSize: Qt.size(100, 80)
		color: "#0000ff"

		onWidthChanged: root.report(floater, "floater")
		onHeightChanged: root.report(floater, "floater")
		onVisibleChanged: SandboxHost.send("floater", {
			visible: visible
		})
	}

	Instantiator {
		id: more

		model: 0

		PanelWindow {
			implicitWidth: 20
			implicitHeight: 20
			exclusionMode: ExclusionMode.Ignore
			anchors.left: true
		}
	}

	SandboxWindow {
		id: embedded

		name: "embedded"
		implicitWidth: 30
		implicitHeight: 30
	}

	PopupWindow {
		id: inner

		anchor.window: embedded
		implicitWidth: 80
		implicitHeight: 50
		color: "#ffff00"
	}

	Component.onCompleted: SandboxHost.send("screens", {
		names: Quickshell.screens.map(screen => screen.name),
		width: Quickshell.screens[0]?.width ?? 0,
		height: Quickshell.screens[0]?.height ?? 0
	})

	Connections {
		target: SandboxHost

		function onMessage(name, data) {
			const window = data?.window === "card" ? card : data?.window === "floater" ? floater : bar;

			if (name === "show") {
				window.visible = data.visible;
			} else if (name === "height") {
				window.implicitHeight = data.height;
			} else if (name === "menu") {
				menu.visible = data.visible;
			} else if (name === "inner") {
				inner.visible = data.visible;
			} else if (name === "far") {
				far.visible = data.visible;
			} else if (name === "keyboard") {
				root.keyboard = data.keyboard;
			} else if (name === "geometry") {
				card.implicitWidth = data.width;
				card.implicitHeight = data.height;
				for (const side of ["top", "bottom", "left", "right"]) {
					card.anchors[side] = data.anchors.includes(side);
					card.margins[side] = data.margins?.[side] ?? 0;
				}
				card.exclusionMode = data.zone === undefined ? ExclusionMode.Ignore : ExclusionMode.Normal;
				if (data.zone !== undefined)
					card.exclusiveZone = data.zone;
			} else if (name === "least") {
				floater.minimumSize = Qt.size(data.width, data.height);
				// The bounds go with the next content.
				floater.color = Qt.darker(floater.color, 1.1);
			} else if (name === "more") {
				more.model = data.count;
			} else if (name === "animate") {
				root.animate = data.running;
			} else if (name === "menuOnClick") {
				root.menuOnClick = true;
			} else if (name === "ping") {
				SandboxHost.send("pong", null);
			}
		}
	}
}
