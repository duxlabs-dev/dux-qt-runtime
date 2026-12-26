// Numbers and texts of spin boxes in other locales.
import QtQuick
import QtQuick.Controls.Basic
ApplicationWindow { id: w; width: 200; height: 200; visible: true
 SpinBox { id: s; value: 1234567; to: 9999999; from: -9999999; editable: true; onDisplayTextChanged: console.log("text", displayText) }
 DoubleSpinBox { id: d; value: 1234.5; to: 9999999; decimals: 2; editable: true }
 function p(f, t, o) { try { return f(t, o) } catch (e) { return '!' } }
 Component.onCompleted: {
  console.log(typeof s.textFromValue, typeof s.valueFromText)
  for (const l of ["C", "en_US", "de_DE", "hi_IN", "ar_EG", "fr_FR"]) { const o = Qt.locale(l); w.locale = o; console.log(l, s.displayText, s.contentItem.text, d.displayText, s.textFromValue(1234567, o), p(s.valueFromText, "1234567", o), p(s.valueFromText, "1,234", o), p(s.valueFromText, "1.234", o), d.textFromValue(1234.5, o), p(d.valueFromText, "1.234,5", o), s.validator, s.validator.locale, s.validator.bottom, s.validator.top) }
  w.locale = Qt.locale("de_DE"); s.contentItem.text = "7.654.321"; s.contentItem.accepted(); console.log(s.value, s.displayText)
  for (const t of ["", "x", "12x", " 5", "1.2.3", "5,5"]) { try { console.log(JSON.stringify(t), s.valueFromText(t, s.locale)) } catch (e) { console.log(t, e) } }
  s.textFromValue = (v, l) => v + l.name; console.log(s.displayText); w.locale = Qt.locale("fr_FR"); console.log(s.displayText)
  Qt.quit() }
}
