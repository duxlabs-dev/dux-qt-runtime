// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property bool running
    property var processId
    property var command: []
    property string workingDirectory
    property var environment
    property bool clearEnvironment
    property var stdout: null
    property var stderr: null
    property bool stdinEnabled
    signal started()
    signal exited(var exitCode, var exitStatus)
    signal environmentClearChanged()
    signal stdoutParserChanged()
    signal stderrParserChanged()
    function exec(command) {}
    function write(data) {}
    function startDetached() {}
    function postReload() {}
}
