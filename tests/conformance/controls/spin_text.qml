// When a spin box writes its value, in which locale, and with whose function.
import QtQuick
import QtQuick.Controls.Basic
Item { width: 200; height: 200
 SpinBox { id: a; onDisplayTextChanged: console.log("a text", displayText); Component.onCompleted: console.log("a done") }
 SpinBox { value: 5; onDisplayTextChanged: console.log("b text", displayText); onValueChanged: console.log("b value", value, displayText); Component.onCompleted: console.log("b done") }
 SpinBox { value: 5; textFromValue: (v, l) => { console.log("c asked", v, l.name); return "<" + v + ">" } onDisplayTextChanged: console.log("c text", displayText); Component.onCompleted: console.log("c done") }
 SpinBox { value: 500; to: 100; onDisplayTextChanged: console.log("d text", displayText); onValueChanged: console.log("d value", value, displayText); Component.onCompleted: console.log("d done") }
 DoubleSpinBox { value: 5; onDisplayTextChanged: console.log("e text", displayText); onValueChanged: console.log("e value", value, displayText); Component.onCompleted: console.log("e done") }
 DoubleSpinBox { value: 500; to: 100; textFromValue: (v, l) => { console.log("f asked", v); return "<" + v + ">" } onDisplayTextChanged: console.log("f text", displayText); Component.onCompleted: console.log("f done") }
 SpinBox { property int n: 3; value: n; textFromValue: v => "<" + v + n + ">"; onDisplayTextChanged: console.log("g text", displayText); Component.onCompleted: { console.log("g done", displayText); n = 4; console.log(displayText) } }
 SpinBox { id: h; locale: Qt.locale("de_DE"); value: 5555; to: 9999; onDisplayTextChanged: console.log("h text", displayText)
   Component.onCompleted: { console.log("h done", displayText); textFromValue = v => "!" + v; console.log(displayText); value++; console.log(displayText); textFromValue = undefined; console.log(displayText); value++; console.log(displayText); value = 99999; console.log(displayText); to = 7; console.log(displayText); from = 8; console.log(displayText)  } }
 Component.onCompleted: { console.log(a.displayText); Qt.quit() }
}
