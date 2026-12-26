import QtQuick

Item {
    IntValidator { id: i }
    DoubleValidator { id: d }
    RegularExpressionValidator { id: x }
    IntValidator { id: range; bottom: -5; top: 300 }
    DoubleValidator { id: places; decimals: 2; bottom: 0; top: 10 }
    DoubleValidator { id: standard; notation: DoubleValidator.StandardNotation; bottom: -1; top: 1000 }
    TextInput { id: t; onAcceptableInputChanged: console.log("acceptableInput", acceptableInput) }


    Component.onCompleted: {
        console.log(i.bottom, i.top, d.bottom, d.top, d.decimals, d.notation, x.regularExpression);
        const all = [range, places, standard];
        for (const s of ["", "-", "+", "5", "-5", "-6", "+7", "300", "301", "3000", "007", " 5", "5 ", "5.", "5.1", "5.12", "5.123", ".5", "-0.5", "1e2", "1e", "1E-2", "10.5", "1,000", "abc", "0x1", "--1", "1000", "1001", "99999999999"]) {
            t.text = s;
            console.log("'" + s + "'", all.map(v => { t.validator = v; return t.acceptableInput; }).join(" "));
        }
        t.validator = null;
        x.regularExpression = /[a-c]+\d/i;
        t.text = "AB1";
        t.validator = x;
        console.log(t.acceptableInput);
        t.text = "xAB1";
        t.validator = i;
        t.text = "12";
        i.top = 11;
        console.log(t.acceptableInput);
        Qt.quit();
    }
}
