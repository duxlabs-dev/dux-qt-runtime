function body(s) {
    const from = s.indexOf("<body"), to = s.indexOf("</body>")
    return from < 0 ? s : s.slice(s.indexOf("\n", from) + 1, to)
        .replace(/ margin-top:0px; margin-bottom:0px; margin-left:0px; margin-right:0px; -qt-block-indent:0; text-indent:0px;/g, "~")
        .replace(/margin-left:0px; margin-right:0px; -qt-block-indent:0; text-indent:0px;/g, "")
        .replace(/margin-top: 0px; margin-bottom: 0px; margin-left: 0px; margin-right: 0px; /g, "")
}
