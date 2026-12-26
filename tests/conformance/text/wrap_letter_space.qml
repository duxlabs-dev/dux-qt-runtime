import QtQuick

// The spaces after a letter that is itself too wide stay on its line.
Item { component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 14; wrapMode: Text.WrapAnywhere; text: "two three" }
  T { width: 5 } T { width: 12 } T { width: 20 } T { width: 5; text: "a  b" } T { width: 10; text: "a b c" } T { width: 5; wrapMode: Text.WordWrap; text: "a  b" } T { width: 5; textFormat: Text.RichText }
  Component.onCompleted: { Array.from(children).forEach(o => console.log(o.width, o.text, o.lineCount, o.contentWidth, o.contentHeight)); Qt.quit() } }
