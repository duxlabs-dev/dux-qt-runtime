import QtQml

QtObject {
    Component.onCompleted: {
        for (const length of [10, 70]) {
            const start = "a".repeat(length)
            for (const end of ["\n", "\r", "\r\n"]) {
                const text = start + end + "b" + end
                console.log(length, JSON.stringify([
                    text.replace(new RegExp(end, "g"), " ").slice(length),
                    text.replace(new RegExp(end), "").slice(length),
                    text.split(new RegExp(end)).length
                ]))
            }
        }
        Qt.quit()
    }
}
