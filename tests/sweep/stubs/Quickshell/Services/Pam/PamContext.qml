// Written by make_stubs.py.
import QtQuick
import "../../"

QtObject {
    id: root
    property bool active
    property string config
    property string configDirectory
    property string user
    property string message
    property bool messageIsError
    property bool responseRequired
    property bool responseVisible
    signal completed(var result)
    signal error(var error)
    signal pamMessage()
    function start() { return false }
    function abort() {}
    function respond(response) {}
}
