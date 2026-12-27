import QtQuick

FileViewInternal {
    property string path
    property bool preload: true
    property bool blockLoading
    property bool blockAllReads
    property bool printErrors: true

    function text() { return ""; }
    function data() { return null; }
}
