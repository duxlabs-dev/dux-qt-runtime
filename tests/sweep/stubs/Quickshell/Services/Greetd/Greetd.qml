// Written by make_stubs.py.
pragma Singleton
import QtQuick
import "../../"

QtObject {
    id: root
    property bool available
    property int state
    property string user
    signal authMessage(var message, var error, var responseRequired, var echoResponse)
    signal authFailure(var message)
    signal readyToLaunch()
    signal launched()
    signal error(var error)
    function createSession(user) {}
    function cancelSession() {}
    function respond(response) {}
    function launch(command) {}
}
