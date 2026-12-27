import QtQuick
import QtQuick.Controls.impl
Item {
    Component.onCompleted: {
        console.log(PlatformTheme.SystemFont,PlatformTheme.FixedFont,PlatformTheme.MessageDialog,PlatformTheme.MenuPalette)
        console.log(PlatformTheme.themeHint(PlatformTheme.WheelScrollLines), PlatformTheme.themeHint(PlatformTheme.FlickDeceleration))
        console.log(PlatformTheme.themeHint(PlatformTheme.ButtonPressKeys), PlatformTheme.themeHint(PlatformTheme.CursorFlashTime))
        Qt.quit()
    }
}
