#!/usr/bin/env python3
"""Leaves out of a `--missing` report what QML can't reach in Qt either: reads it from stdin and writes it to stdout."""
import json
import os
import re
import sys

# What a type that can't be created is looked at through.
WITNESS = {"Animation": "NumberAnimation", "Animator": "XAnimator", "ImageBase": "Image", "ItemView": "ListView",
           "PaintedItem": "Canvas", "Positioner": "Row", "PointerHandler": "TapHandler"}
# The engine's own types, which aren't in the list of what modules register.
BUILT_IN = {"color", "font", "matrix4x4", "quaternion", "vector2d", "vector3d", "vector4d"}
FIELD = re.compile(r"(attached )?(enum (\w+)|methods|signals|properties) \(([^)]*)\)")


def probe(engine, uri, name, body, look):
    from PySide6.QtCore import QUrl
    from PySide6.QtQml import QQmlComponent
    component = QQmlComponent(engine)
    text = f"""import QtQml
        import QtQuick
        import {uri} as A
        Item {{ id: root; {body}
            function look(asked) {{
                const has = (o, n) => {{ try {{ return n in o || o[n] !== undefined }} catch (e) {{ return false }} }}
                return JSON.stringify(JSON.parse(asked).filter(n => {look}))
            }}
        }}"""
    component.setData(text.encode(), QUrl("file:///probe.qml"))
    root = component.create()
    return component, root


def ask(engine, uri, name, attached, enum, names):
    """The names there are, or `None` where Qt can't tell."""
    from PySide6.QtCore import QMetaObject, Q_ARG, Q_RETURN_ARG
    made = WITNESS.get(name, name)
    ways = [("", f"has(A.{name}, n) || has(A.{name}.{enum}, n)")] if enum else \
        [("", f"has(A.{name}, n)")] if attached else \
        [(f"property var made: A.{made} {{}}", "has(root.made, n)"),
         (f"A.{made} {{ id: made }}", "has(made, n)"), ("", f"has(A.{name}, n)")]
    for body, look in ways:
        component, root = probe(engine, uri, name, body, look)
        if root is None:
            continue
        found = QMetaObject.invokeMethod(root, "look", Q_RETURN_ARG("QVariant"), Q_ARG("QVariant", json.dumps(names)))
        return set(json.loads(found))
    return None


def count(section):
    """Its line of numbers, for what is left."""
    text = section[0]
    missing = re.search(r"^\*\*Missing types\*\* — (.*)", text, re.M)
    types = len(missing[1].split(", ")) if missing else 0
    text = re.sub(r"\d+ missing", f"{types} missing", text, count=1)
    return re.sub(r"\d+ with member gaps", f"{len(re.findall('^- ', text, re.M))} with member gaps", text, count=1)


def main():
    os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
    from PySide6.QtCore import qInstallMessageHandler
    from PySide6.QtGui import QGuiApplication
    from PySide6.QtQml import QQmlEngine
    qInstallMessageHandler(lambda *_: None)
    app = QGuiApplication([])
    engine = QQmlEngine()
    uri, out = None, []
    for line in sys.stdin.read().split("\n"):
        if line.startswith("## "):
            uri = line[3:]
        if line.startswith("**Missing types** — "):
            names = [n for n in line[20:].split(", ") if n not in BUILT_IN]
            out += [line[:20] + ", ".join(names)] if names else []
            continue
        kind = re.match(r"- \*\*(\w+)\*\* — ", line)
        if not kind:
            out.append(line)
            continue
        kept = []
        for attached, what, enum, names in FIELD.findall(line):
            names = names.split(", ")
            found = ask(engine, uri, kind[1], attached, enum, names)
            if found is None:
                print(f"{uri}.{kind[1]} can't be looked at", file=sys.stderr)
            names = [n for n in names if found is None or n in found]
            if names:
                kept.append(f"{attached}{what} ({', '.join(names)})")
        if kept:
            out.append(kind[0] + " · ".join(kept))
    text = "\n".join(out)
    text = re.sub(r"## .*?(?=\n## |\Z)", count, text, flags=re.S)
    print(re.sub(r"\n{3,}", "\n\n", text).strip())
    sys.stdout.flush()
    os._exit(0)


if __name__ == "__main__":
    main()
