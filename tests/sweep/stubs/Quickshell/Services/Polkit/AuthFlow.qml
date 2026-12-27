// Written by make_stubs.py.
import QtQuick
import "../../"

QtObject {
    id: root
    property string message
    property string iconName
    property string actionId
    property string cookie
    property var identities: []
    property var selectedIdentity: null
    property bool isResponseRequired
    property string inputPrompt
    property bool responseVisible
    property string supplementaryMessage
    property bool supplementaryIsError
    property bool isCompleted
    property bool isSuccessful
    property bool isCancelled
    property bool failed
    signal authenticationSucceeded()
    signal authenticationFailed()
    signal authenticationRequestCancelled()
    function request(message, echo) {}
    function completed(gainedAuthorization) {}
    function showError(message) {}
    function showInfo(message) {}
    function submit(value) {}
    function cancelAuthenticationRequest() {}
}
