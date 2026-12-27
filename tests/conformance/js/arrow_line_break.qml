import QtQml
import "arrow_line_break/script.js" as Script
import "arrow_line_break/module.mjs" as Module

QtObject {
    Component.onCompleted: {
        console.log(Script.next(1), Script.nested(2)(3), Script.windows(4))
        console.log(Module.next(1), Module.nested(2)(3), Module.fallback(5))
        for (const fail of [Script.fail, Module.fail]) {
            try {
                fail(null)
            } catch (e) {
                console.log(e.lineNumber, e.message)
            }
        }
        Qt.quit()
    }
}
