import QtQuick

Item {
    TextInput {
        id: line
        validator: RegularExpressionValidator { regularExpression: /foo/m }
    }
    TextInput {
        id: open
        validator: RegularExpressionValidator { regularExpression: /^foo$|^bar$/m }
    }

    function type(input, text) {
        input.clear()
        input.insert(0, text)
        console.log(JSON.stringify(text), JSON.stringify(input.text), input.acceptableInput)
    }

    Component.onCompleted: {
        for (const input of [line, open])
            for (const text of ["x", "fo", "foo", "foox", "bar"])
                type(input, text)
        Qt.quit()
    }
}
