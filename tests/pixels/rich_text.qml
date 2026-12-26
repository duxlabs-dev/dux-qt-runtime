import QtQuick

// Tables and pictures in rich, styled and Markdown text.
Rectangle {
    width: 440
    height: 340

    component T: Text {
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        textFormat: Text.RichText
        baseUrl: Qt.resolvedUrl("../conformance/text/")
    }
    component S: T { textFormat: Text.StyledText }

    Grid {
        x: 5; y: 5
        columns: 4
        columnSpacing: 20
        rowSpacing: 15

        T { text: '<table border=1><tr><td>ab</td><td>cd</td></tr></table>' }
        T { text: '<table border=4 cellspacing=4><tr><td>ab</td><td>cd</td></tr></table>' }
        T { text: '<table border=1 cellspacing=0 style="border-color:#ff0000;border-style:solid"><tr><td>ab</td><td>cd</td></tr></table>' }
        T { text: '<table border=1 style="border-collapse:collapse"><tr><td>ab</td><td>cd</td></tr><tr><td>e</td><td>f</td></tr></table>' }
        T { text: '<table border=0 cellspacing=4 bgcolor=yellow><tr bgcolor="#80ff80"><td>ab</td><td bgcolor=cyan>cd</td></tr></table>' }
        T { textFormat: Text.MarkdownText; text: '|ab|cd|\n|-|-|\n|e|f|' }
        T { text: '<table border=3 bordercolor=blue cellpadding=5><tr><td bgcolor=yellow>ab</td><td>cd</td></tr></table>' }
        T { text: '<table border=1><tr><td rowspan=2 bgcolor=cyan>ab</td><td>c<br>d</td></tr><tr><td colspan=2 bgcolor=yellow>e</td></tr></table>' }
        T { text: 'a <img src="images/red.png"> b' }
        T { text: 'a <img src="images/red.png" width="48"> b' }
        T { text: 'a <img src="images/red.png" width="20" height="40" align="middle"> b' }
        T { text: 'a <img src="images/red.png" width="20" height="40" align="top"> b' }
        S { text: 'a <img src="images/red.png"> b' }
        S { text: 'a <img src="images/red.png" width="12" height="4" align="top"> b' }
        S { text: 'a <img src="images/red.png" width="12" height="4" align="middle"> b' }
        S { text: 'a <img src="images/red.png" width="20" height="40"> b<br>c' }
        T { width: 120; wrapMode: Text.Wrap; text: '<table width="100%" border=1><tr><th>head</th><td>some words that wrap</td></tr></table>' }
        T { textFormat: Text.MarkdownText; text: 'x\n\n![x](images/red.png)\n\n- y' }
        T { text: '<table><tr><td>a<table border=1><tr><td>in</td></tr></table></td><td valign=bottom>b</td></tr></table>' }
        T { text: 'x<hr>y' }
    }
}
