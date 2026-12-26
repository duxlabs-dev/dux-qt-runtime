import QtQuick

Window {
    visible: true; width: 400; height: 300; title: "Texts"
    Text { text: "plain"; width: 50; height: 10 }
    Text { text: "named"; Accessible.name: "name"; width: 50; height: 10 }
    Text { text: "described"; Accessible.description: "about"; width: 50; height: 10 }
    Text { text: "heading"; Accessible.role: Accessible.Heading; width: 50; height: 10 }
    Text { text: "static"; Accessible.role: Accessible.StaticText; width: 50; height: 10 }
    Text { text: "off"; Accessible.name: "off"; enabled: false; width: 50; height: 10 }
    TextInput { id: input; text: "input"; width: 50; height: 10; focus: true }
    TextInput { text: "named input"; Accessible.name: "In"; width: 50; height: 10 }
    TextInput { text: "secret"; echoMode: TextInput.Password; width: 50; height: 10 }
    TextInput { text: "none"; echoMode: TextInput.NoEcho; width: 50; height: 10 }
    TextInput { text: "fixed"; readOnly: true; width: 50; height: 10 }
    TextInput { text: "12"; inputMask: "99/99"; width: 50; height: 10 }
    TextInput { text: "ignored"; Accessible.ignored: true; width: 50; height: 10 }
    TextInput { text: "role"; Accessible.role: Accessible.SpinBox; width: 50; height: 10 }
    TextEdit { text: "edit\nmore"; width: 50; height: 30 }
    TextEdit { text: "fixed"; readOnly: true; width: 50; height: 30 }
    TextEdit { text: "off"; enabled: false; width: 50; height: 30 }
}
//! e input.text = "other"
