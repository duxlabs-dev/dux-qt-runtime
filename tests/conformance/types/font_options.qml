import QtQuick

QtObject {
    Component.onCompleted: {
        console.log(Qt.font({family:"Demo", pixelSize:12}))
        console.log(Qt.font({family:"Demo", pointSize:12}))
        console.log(Qt.font({family:"Demo", pointSize:11.5, bold:true, italic:true, underline:true, strikeout:true, overline:true, letterSpacing:1, wordSpacing:3, kerning:false}))
        console.log(Qt.font({family:"Demo", styleName:"Large", pixelSize:15}))
        console.log(Qt.font({family:"Demo", pixelSize:17, underline:true, overline:true, strikeout:true}))
        console.log(Qt.font({family:"Demo", pointSize:12, letterSpacing:2, wordSpacing:4, capitalization:1, hintingPreference:2}))
        console.log(Qt.font({family:"Demo", bold:true}))
        Qt.quit()
    }
}
