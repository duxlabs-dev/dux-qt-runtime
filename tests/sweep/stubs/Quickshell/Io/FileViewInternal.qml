// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property bool blockWrites
    property bool atomicWrites
    property bool watchChanges
    signal loaded()
    signal loadFailed(var error)
    signal saved()
    signal saveFailed(var error)
    signal fileChanged()
    signal adapterUpdated()
    signal pathChanged()
    signal internalTextChanged()
    signal internalDataChanged()
    signal textChanged()
    signal dataChanged()
    signal preloadChanged()
    signal loadedOrAsyncChanged()
    signal blockLoadingChanged()
    signal blockAllReadsChanged()
    signal printErrorsChanged()
    function operationFinished() {}
    function waitForJob() { return false }
    function reload() {}
    function writeAdapter() { return false }
    function setData(data) { return false }
    function setText(text) { return false }
    default property QtObject adapter
}
