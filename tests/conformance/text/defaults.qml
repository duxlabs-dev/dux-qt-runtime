import QtQuick

Item {
    Text { id: t }

    Component.onCompleted: {
        const names = ["text", "color", "linkColor", "style", "styleColor", "horizontalAlignment", "effectiveHorizontalAlignment", "verticalAlignment", "wrapMode", "lineCount", "truncated", "maximumLineCount", "textFormat", "elide", "lineHeight", "lineHeightMode", "baseUrl", "minimumPixelSize", "minimumPointSize", "fontSizeMode", "renderType", "hoveredLink", "renderTypeQuality", "padding", "topPadding", "leftPadding", "rightPadding", "bottomPadding", "implicitWidth", "contentWidth", "paintedWidth"];
        names.forEach(n => console.log(n, t[n]));
        Qt.quit();
    }
}
