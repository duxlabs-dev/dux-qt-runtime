import QtQml
import "../modules/noexport.mjs" as Broken
QtObject {
    property string kind: typeof Broken
}
