import QtQuick
import Qt.labs.platform as P

Item {
    id: root
    property bool done: false

    P.ColorDialog {
        id: colors
        onColorChanged: console.log("color", color)
        onOptionsChanged: console.log("color options", options)
        onResultChanged: console.log("color result", result)
        onAccepted: console.log("color accepted")
        onRejected: console.log("color rejected")
    }
    P.FontDialog {
        id: fonts
        onFontChanged: console.log("font", font.pixelSize)
        onOptionsChanged: console.log("font options", options)
        onAccepted: console.log("font accepted")
    }
    P.MessageDialog {
        id: message
        onTextChanged: console.log("text", text)
        onInformativeTextChanged: console.log("informative", informativeText)
        onDetailedTextChanged: console.log("detailed", detailedText)
        onButtonsChanged: console.log("buttons", buttons)
        onResultChanged: console.log("message result", result)
        onClicked: button => console.log("clicked", button)
        onYesClicked: console.log("yes")
        onAccepted: console.log("message accepted")
        onRejected: console.log("message rejected")
    }

    Component.onCompleted: {
        console.log("-- color");
        console.log(colors.color, colors.currentColor, colors.options);
        colors.color = "red";
        console.log(colors.currentColor);
        colors.currentColor = "blue";
        colors.reject();
        console.log(colors.color, colors.currentColor);
        colors.accept();
        colors.options = P.ColorDialog.ShowAlphaChannel;
        try { colors.options = undefined; } catch (e) { console.log("stays", colors.options); }
        console.log(P.ColorDialog.NoButtons, P.ColorDialog.DontUseNativeDialog, P.ColorDialog.NoEyeDropperButton);
        console.log("-- font");
        fonts.font.pixelSize = 20;
        console.log(fonts.currentFont.pixelSize);
        fonts.currentFont.pixelSize = 30;
        fonts.accept();
        fonts.options = P.FontDialog.MonospacedFonts;
        console.log(P.FontDialog.ScalableFonts, P.FontDialog.NonScalableFonts, P.FontDialog.ProportionalFonts, P.FontDialog.NoButtons);
        console.log("-- message");
        console.log(message.buttons);
        message.text = "a";
        message.informativeText = "b";
        message.detailedText = "c";
        message.buttons = P.MessageDialog.Yes | P.MessageDialog.No;
        message.clicked(P.MessageDialog.Yes);
        message.yesClicked();
        message.done(P.MessageDialog.Yes);
        message.accept();
        message.reject();
        console.log(P.MessageDialog.NoButton, P.MessageDialog.Ok, P.MessageDialog.Save, P.MessageDialog.SaveAll, P.MessageDialog.Open,
                    P.MessageDialog.YesToAll, P.MessageDialog.NoToAll, P.MessageDialog.Abort, P.MessageDialog.Retry, P.MessageDialog.Ignore,
                    P.MessageDialog.Close, P.MessageDialog.Cancel, P.MessageDialog.Discard, P.MessageDialog.Help, P.MessageDialog.Apply,
                    P.MessageDialog.Reset, P.MessageDialog.RestoreDefaults);
        console.log(P.StandardPaths.LocateFile, P.StandardPaths.LocateDirectory, typeof P.StandardPaths.writableLocation);
        done = true;
    }
}
