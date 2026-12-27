import QtQuick

QtObject {
    function asInt(x: int): int { console.log("int", typeof x, x); return x }
    function asReal(x: real): real { console.log("real", typeof x, x); return x }
    function asString(x: string): string { console.log("string", typeof x, x); return x }
    function asBool(x: bool): bool { console.log("bool", typeof x, x); return x }
    function intResult(): int { return undefined }
    function realResult(): real { return undefined }
    function stringResult(): string { return null }
    Component.onCompleted: {
        console.log(asInt(undefined), asReal(undefined), asString(undefined), asBool(undefined))
        console.log(asInt(null), asReal(null), asString(null), asBool(null))
        console.log(asInt(), asReal(), asString(), asBool())
        console.log(intResult(), realResult(), stringResult())
        Qt.quit()
    }
}
