import QtQuick
import QtQuick as Quick
import "enum_order"

// An enum lists none of its keys, but Qt.enumValueToStrings gives them in the order they were declared.
QtObject {
    property bool done
    function show(name, e) {
        const seen = []
        for (const k in e) seen.push(k)
        console.log(name, typeof e, String(e), seen.length, Object.keys(e).length, Reflect.ownKeys(e).length, JSON.stringify(e))
    }
    function strings(e, v) {
        try { return JSON.stringify(Qt.enumValueToStrings(e, v)) + Qt.enumValueToString(e, v) } catch (x) { return String(x) }
    }
    Component.onCompleted: {
        show("Mixed", Holder.Mixed)
        show("HAlignment", Text.HAlignment)
        show("qualified", Quick.Text.WrapMode)
        show("Locale", Locale.FormatType)
        const e = Holder.Mixed
        console.log(e.Second, e.Missing, "Second" in e, e.hasOwnProperty("Second"), e === Holder.Mixed, e == Holder.Mixed)
        console.log(strings(e, 10), strings(e, -1), strings(e, 11))
        console.log(strings(Text.WrapMode, 4), strings(Text.TextFormat, Text.RichText), strings(Text.TextStyle, 1))
        console.log(strings(Image.Status, 1), strings(Easing.Type, Easing.InQuad), Qt.enumStringToValue(e, "Same"))
        done = true
    }
}
