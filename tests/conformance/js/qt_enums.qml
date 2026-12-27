import QtQuick

QtObject {
    enum Choice { First, Second, Third }
    Component.onCompleted: {
        try { console.log(Qt.enumStringToValue(Qt, "AlignmentFlag", "AlignLeft")) } catch (e) { console.log(String(e)) }
        try { console.log(Qt.enumValueToString(Qt, "AlignmentFlag", Qt.AlignRight)) } catch (e) { console.log(String(e)) }
        try { console.log(Qt.enumStringToValue(Qt.AlignmentFlag, "AlignLeft")) } catch (e) { console.log(String(e)) }
        try { console.log(Qt.enumStringToValue(Qt, "AlignLeft")) } catch (e) { console.log(String(e)) }
        try { console.log(Qt.enumStringToValue(Locale.FormatType, "ShortFormat")) } catch (e) { console.log(String(e)) }
        try { console.log(Qt.enumValueToString(Locale.FormatType, 1), Qt.enumValueToStrings(Locale.FormatType, 1)) } catch (e) { console.log(String(e)) }
        try { console.log(Qt.enumStringToValue(Locale.FormatType, "Bogus")) } catch (e) { console.log(String(e)) }
        try { console.log(Qt.enumValueToString(Locale.FormatType, 88)) } catch (e) { console.log(String(e)) }
        try { console.log(Qt.enumValueToStrings(Locale.FormatType, 88)) } catch (e) { console.log(String(e)) }
        Qt.quit()
    }
}
