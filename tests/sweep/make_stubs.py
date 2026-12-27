#!/usr/bin/env python3
"""Writes a QML file for each type a built Quickshell declares in its .qmltypes files.

make_stubs.py <Quickshell folder of a build's qml_modules>. Files in stubs/ that don't start with
its first line are written by hand and stay.
"""

import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
MARK = "// Written by make_stubs.py.\n"
SIMPLE = {
    "bool": "bool", "int": "int", "uint": "int", "qint32": "int", "quint32": "int", "qsizetype": "int",
    "QString": "string", "double": "real", "float": "real", "qreal": "real", "QColor": "color", "QUrl": "url",
    "QRectF": "rect", "QRect": "rect", "QSize": "size", "QSizeF": "size", "QPointF": "point", "QQmlComponent": "Component",
}
RESULTS = {"bool": "false", "int": "0", "real": "0", "string": '""'}
# Objects of a type that are set through as `anchor.window`.
GROUPS = ("PopupAnchor",)
# What a window's own properties would clash with in an Item.
WINDOW = """    property var contentItem: content
    property int wlr_layer
    property string wlr_namespace
    property int wlr_keyboardFocus
    property int wlr_exclusiveZone
    property int wlr_exclusionMode
    property var wlr_margins
    property bool wlr_focusOnMap
    default property alias data: content.data
    readonly property Item contentItem_: Item {
        id: content
        width: root.width
        height: root.height
    }
"""


def parse(text):
    """The blocks of a .qmltypes file as (name, {key: value}, [blocks])."""
    tokens = re.findall(r'"(?:\\.|[^"\\])*"|[\w.\-]+|[{}\[\]:;,]', re.sub(r"//.*", "", text))
    at = tokens.index("Module")

    def value():
        nonlocal at
        if tokens[at] in "[{":
            end = {"[": "]", "{": "}"}[tokens[at]]
            found = []
            at += 1
            while tokens[at] != end:
                if tokens[at][0] == '"':
                    found.append(tokens[at][1:-1])
                at += 1
            at += 1
            return found
        at += 1
        return tokens[at - 1].strip('"')

    def block():
        nonlocal at
        name, keys, inner = tokens[at], {}, []
        at += 2
        while tokens[at] != "}":
            if tokens[at] == ";":
                at += 1
            elif tokens[at + 1] == "{":
                inner.append(block())
            else:
                key = tokens[at]
                at += 2
                keys[key] = value()
        at += 1
        return name, keys, inner

    return block()[2]


def lower(name):
    return re.fullmatch(r"[a-z]\w*", name) is not None


def write(types, component, module, name, singleton):
    chain = []
    at = component
    while at:
        chain.append(at)
        at = types.get(at[1].get("prototype"))
    names = {c[1]["name"] for c in chain}
    window = "WindowInterface" in names
    item = any(c[1].get("prototype", "").startswith("QQuickItem") for c in chain)
    made = {t: next((e for m, e in c[3] if m in (module, "Quickshell")), None) for t, c in types.items()}
    lines, seen = [], set()
    # C++ can have a signal of a property's name, QML can't.
    signals = {k.get("name") for c in chain for kind, k, _ in c[2] if kind == "Signal"}
    if item:
        seen.update(("x", "y", "width", "height", "visible", "enabled", "data", "children"))
    for _, _, inner, _ in chain:
        for kind, k, parts in inner:
            n = k.get("name", "")
            if kind == "Enum":
                values = [v for v in k.get("values", []) if v not in seen]
                seen.update(values)
                if values:
                    lines.append(f"    enum {n[0].upper()}{n[1:]} {{ {', '.join(values)} }}")
            elif kind == "Property" and lower(n) and n not in seen | signals and not (window and n in ("data", "contentItem")):
                seen.add(n)
                t = k.get("type", "")
                own = made.get(t)
                group = own and own != name and (types[t][1].get("accessSemantics") == "value" or t in GROUPS)
                if k.get("isList") or "List" in t or "QML" in t:
                    text = f"property var {n}: []"
                elif t.endswith("ObjectModel") or t.startswith("ObjectModel"):
                    text = f"property var {n}: ({{ values: [] }})"
                elif t in SIMPLE:
                    text = f"property {SIMPLE[t]} {n}"
                elif group:
                    own = own[0].upper() + own[1:]
                    text = f"property {own} {n}: {own} {{}}"
                elif t in types and types[t][1].get("accessSemantics") == "none":
                    text = f"property int {n}"
                elif k.get("isPointer"):
                    text = f"property var {n}: null"
                else:
                    text = f"property {'int' if '::' in t else 'var'} {n}"
                lines.append(f"    {text}")
    for _, _, inner, _ in chain:
        for kind, k, parts in inner:
            n = k.get("name", "")
            given = [p[1].get("name") or f"a{i}" for i, p in enumerate(parts) if p[0] == "Parameter"]
            if kind == "Signal" and lower(n) and n not in seen:
                changed = n.endswith("Changed") and n[:-7] in seen
                if not changed:
                    lines.append(f"    signal {n}({', '.join(f'var {p}' for p in given)})")
                seen.add(n)
            elif kind == "Method" and lower(n) and n not in seen and not re.match(r"on[A-Z]|destroy$|signal$", n):
                seen.add(n)
                result = RESULTS.get(SIMPLE.get(k.get("type", ""), ""), "null") if "type" in k else ""
                body = f"{{ return {result} }}" if result else "{}"
                lines.append(f"    function {n}({', '.join(given)}) {body}")
    default = next((c[1]["defaultProperty"] for c in chain if "defaultProperty" in c[1]), None)
    if window:
        lines = [line for line in lines if not re.match(r"    property \w+ (implicitWidth|implicitHeight|visible)$", line)]
        lines += ["    property real implicitWidth: 100", "    property real implicitHeight: 100", "    property bool visible: true"]
        lines = [re.sub(r"property int (width|height)$", lambda m: f"property int {m[1]}: implicit{m[1].title()}", x) for x in lines]
        lines.append(WINDOW.rstrip())
    elif default and not item:
        lines = [line for line in lines if not re.match(rf"    property \S+ {default}\b", line)]
        lists = any(k.get("name") == default and k.get("isList") for c in chain for _, k, _ in c[2])
        t = "Component" if default in ("delegate", "component") else "list<QtObject>" if lists else "QtObject"
        lines.append(f"    default property {t} {default}")
    head = MARK + ("pragma Singleton\n" if singleton else "") + "import QtQuick\n\n"
    if "." in module:
        head = head[:-1] + f'import "{"../" * module.count(".")}"\n\n'
    return head + ("Item" if item else "QtObject") + " {\n    id: root\n" + "\n".join(lines) + "\n}\n"


def main():
    source, stubs = Path(sys.argv[1]), HERE / "stubs"
    for f in stubs.rglob("*.qml"):
        if f.read_text().startswith(MARK):
            f.unlink()
    types = {}
    for f in sorted(source.rglob("*.qmltypes")):
        for kind, keys, inner in parse(f.read_text()):
            exports = []
            for e in keys.get("exports", []):
                module, name = e.split(" ")[0].split("/")
                exports.append((".".join(p for p in module.split(".") if p[0] != "_"), name))
            types[keys["name"]] = (kind, keys, inner, exports)
    for component in types.values():
        for module, name in component[3]:
            name = name[0].upper() + name[1:]
            to = stubs / module.replace(".", "/") / f"{name}.qml"
            if module.startswith("Quickshell") and not to.exists():
                to.parent.mkdir(parents=True, exist_ok=True)
                to.write_text(write(types, component, module, name, component[1].get("isSingleton") == "true"))


if __name__ == "__main__":
    main()
