// Written by make_stubs.py.
pragma Singleton
import QtQuick
import "../"

QtObject {
    id: root
    property bool usingLua
    property string requestSocketPath
    property string eventSocketPath
    property var focusedMonitor: null
    property var focusedWorkspace: null
    property var activeToplevel: null
    property var monitors: ({ values: [] })
    property var workspaces: ({ values: [] })
    property var toplevels: ({ values: [] })
    signal rawEvent(var event)
    function dispatch(request) {}
    function monitorFor(screen) { return null }
    function refreshMonitors() {}
    function refreshWorkspaces() {}
    function refreshToplevels() {}
}
