//@ pragma Env QT_QUICK_CONTROLS_STYLE=Material
//@ pragma UseQApplication
//@ pragma RenderControl
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import qs.Common
import qs.Services
import qs.Modals
import qs.Modules.Lock
import qs.DCommon.Common as DC

ShellRoot {
    Component.onCompleted: {
        DC.Style.theme = Theme
        DC.Style.settings = SettingsData
        DC.I18n.backend = I18n
        DC.Paths.backend = Paths
        DC.Log.backend = Log
        DC.Host.session = SessionService
        DC.Host.cache = CacheData
    }
    // No session lock, system agent or authentication transaction.
    QtObject {
        id: feedback
        property bool authBusy: false
        property bool unlockInProgress: false
        property bool awaitingUserInput: true
        property bool u2fPending: false
        property string u2fState: ""
        property var u2f: ({available:false})
        property string lockMessage: ""
        property string authPromptText: ""
        property string state: ""
        property string fprintState: ""
        property var fprint: ({status:"waiting", tries:1, available:true})
        signal unlockRequested()
        function retryFprintOnActivity() {}
        function submitPassword() { state = "fail" }
    }
    PanelWindow {
        id: panel
        anchors { top: true; bottom: true; left: true; right: true }
        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.keyboardFocus: WlrKeyboardFocus.Exclusive
        LockScreenContent {
            id: screenContent
            anchors.fill: parent
            screenName: panel.screen?.name ?? ""
            pam: feedback
            onInputRevealRequested: revealed => inputRevealed = revealed
            onPasswordEdited: text => passwordBuffer = text
        }
    }
    QtObject {
        id: flow
        property bool isResponseRequired: true
        property string message: "Allow changes to the sample device?"
        property string inputPrompt: "Password:"
        property bool responseVisible: false
        property bool supplementaryIsError: true
        property string supplementaryMessage: ""
        property bool isCompleted: false
        function cancelAuthenticationRequest() {}
        function submit(value) { supplementaryMessage = "Request declined" }
    }
    PolkitAuthModal { id: dialog; currentFlow: flow }
    IpcHandler {
        target: "fixture"
        function present(which: string): string {
            if (which === "polkit") {
                panel.visible = false
                dialog.visible = true
            } else if (which === "denied") {
                flow.supplementaryMessage = "Request declined"
            } else {
                if (screenContent.pam !== feedback) return "MISSING_FIXTURE"
                screenContent.inputRevealed = true
                screenContent.focusPasswordField()
                feedback.state = which === "wrong" ? "fail" : ""
                feedback.fprintState = which === "finger" ? "fail" : ""
                feedback.lockMessage = which === "message" ? "Use your sample device" : ""
            }
            return "FIXTURE " + which
        }
    }
}
