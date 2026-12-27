// Written by make_stubs.py.
import QtQuick
import "../../"

QtObject {
    id: root
    property bool canControl
    property bool canPlay
    property bool canPause
    property bool canTogglePlaying
    property bool canSeek
    property bool canGoNext
    property bool canGoPrevious
    property bool canQuit
    property bool canRaise
    property bool canSetFullscreen
    property string identity
    property string desktopEntry
    property string dbusName
    property real position
    property bool positionSupported
    property real length
    property bool lengthSupported
    property real volume
    property bool volumeSupported
    property var metadata
    property int uniqueId
    property string trackTitle
    property string trackArtist
    property string trackArtists
    property string trackAlbum
    property string trackAlbumArtist
    property string trackArtUrl
    property int playbackState
    property bool isPlaying
    property int loopState
    property bool loopSupported
    property real rate
    property real minRate
    property real maxRate
    property bool shuffle
    property bool shuffleSupported
    property bool fullscreen
    property var supportedUriSchemes: []
    property var supportedMimeTypes: []
    signal trackChanged()
    signal postTrackChanged()
    signal ready()
    function raise() {}
    function quit() {}
    function openUri(uri) {}
    function next() {}
    function previous() {}
    function seek(offset) {}
    function play() {}
    function pause() {}
    function stop() {}
    function togglePlaying() {}
}
