pragma Singleton
import QtQuick

QtObject {
    property var screens: []
    property int processId: 1
    property string shellDir: "/nowhere"
    property string workingDirectory: "/nowhere"
    property string clipboardText
    property bool watchFiles
    property int iconThemeRevision: 0
    property int iconIndexRevision: 0
    property string iconTheme

    function env(name) { return name === "HOME" ? "/home/none" : ""; }
    function iconPath(name) { return ""; }
    function iconFile(name) { return ""; }
    function execDetached(command) {}
    function hasVersion(major, minor) { return true; }
    function reload(hard) {}
    function statePath(path) { return "/nowhere/" + path; }
    function dataPath(path) { return "/nowhere/" + path; }
    function cachePath(path) { return "/nowhere/" + path; }
    function shellPath(path) { return "/nowhere/" + path; }

    function springCoefficients(k, c, m, t) {
        const w = Math.sqrt(k / m), z = c / (2 * Math.sqrt(k * m));
        if (z < 1) {
            const d = w * Math.sqrt(1 - z * z), e = Math.exp(-z * w * t), s = Math.sin(d * t), o = Math.cos(d * t);
            return [e * (o + z * w / d * s), e * s / d, -e * w * w / d * s, e * (o - z * w / d * s)];
        }
        const e = Math.exp(-w * t);
        return [e * (1 + w * t), e * t, -e * w * w * t, e * (1 - w * t)];
    }
    function springFrameCoefficients(k, c, m, t) { return springCoefficients(k, c, m, t); }
}
