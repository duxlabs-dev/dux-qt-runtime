import QtQuick

Item {
    id: root
    function r(n) { return Number(n).toFixed(1); }
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.baselineOffset));
    }
    component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 13; textFormat: Text.StyledText; }
    T { id: styled; text: 'a <img src="red.png"> b'; baseUrl: "images/" }
    T { id: rich; textFormat: Text.RichText; text: 'a <img src="red.png"> b'; baseUrl: "images/" }
    T { id: moved; text: 'a <img src="images/red.png"> b' }
    Text { id: warned; textFormat: Text.StyledText; font.family: "Google Sans Flex"; font.pixelSize: 13; text: '<img src="gone.png"> <img src="gone.png" width="7" height="7"> <img src="other.png">' }
    Text { id: automatic; font.family: "Google Sans Flex"; font.pixelSize: 13; text: 'a <img src="images/red.png"> b' }
    Text { id: elsewhere; font.family: "Google Sans Flex"; font.pixelSize: 13; textFormat: Text.StyledText; text: 'a <img src="image://none/x"> b' }
    Component.onCompleted: {
        console.log(styled.baseUrl, moved.baseUrl);
        size("styled", styled);
        size("rich", rich);
        size("warned", warned);
        size("auto", automatic);
        moved.baseUrl = "nowhere/";
        size("moved", moved);
        moved.baseUrl = undefined;
        size("back", moved);
        Qt.quit();
    }
}
