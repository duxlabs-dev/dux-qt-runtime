// Written by make_stubs.py.
pragma Singleton
import QtQuick
import "../"

QtObject {
    id: root
    property string socketPath
    property var focusedWorkspace: null
    property var focusedMonitor: null
    property var monitors: ({ values: [] })
    property var workspaces: ({ values: [] })
    signal rawEvent(var event)
    signal connected()
    function dispatch(request) {}
    function refreshMonitors() {}
    function refreshWorkspaces() {}
    function findWorkspaceByName(name) { return null }
    function findMonitorByName(name) { return null }
    function monitorFor(screen) { return null }
}
