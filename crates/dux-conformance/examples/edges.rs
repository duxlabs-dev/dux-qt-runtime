//! Generate throwaway QML probes from the registered type tables. See docs/CHECKS.md.
use dux_conformance::files::Files;
use dux_engine::{Engine, Kind, Ty, flag, link::TypeLoc};
use std::{collections::BTreeSet, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::args_os().nth(1).expect("give a new output directory"));
    fs::create_dir(&dir)?;
    let e = Engine::new(Files(None));
    dux_quick::register(&e);
    dux_controls::register(&e);
    for uri in [
        "QtQml",
        "QtQml.Models",
        "QtQuick",
        "QtQuick.Layouts",
        "QtQuick.Shapes",
        "QtQuick.Particles",
        "QtQuick.Effects",
        "QtQuick.Dialogs",
        "QtQuick.Controls",
        "QtQuick.Templates",
    ] {
        let Some(m) = e.module(uri) else { continue };
        let types = m.types.borrow();
        let mut names: Vec<_> = types.keys().copied().collect();
        names.sort_by_key(|name| name.str());
        for name in names {
            let loc = &types[&name];
            let TypeLoc::Class(c) = loc else { continue };
            if !matches!(c.kind, Kind::Creatable) {
                continue;
            }
            let mut props = BTreeSet::new();
            let mut model = false;
            let mut class = Some(*c);
            while let Some(t) = class {
                for p in t.props {
                    if p.flags & (flag::READONLY | flag::CONSTANT) != 0 {
                        continue;
                    }
                    if p.name == "model" && matches!(p.ty, Ty::Var) {
                        model = true;
                    }
                    if matches!(p.ty, Ty::Real | Ty::Int) && !p.name.starts_with('_') {
                        props.insert(p.name);
                    }
                }
                class = t.base;
            }
            if props.is_empty() && !model {
                continue;
            }
            let mut assignments = String::new();
            if model {
                assignments.push_str("        child.model = [1]; child.model = []; child.model = null\n");
            }
            for p in &props {
                assignments += &format!(
                    "        for (let v of [NaN, Infinity, -Infinity, -1, 0, 1]) {{ try {{ child.{p} = v }} catch (err) {{ console.log(String(err)) }} }}\n"
                );
            }
            // Delegates normally receive these required properties from the view.
            let initial = match name.str() {
                "TableViewDelegate" => {
                    ", {tableView: null, model: {}, row: 0, column: 0, current:false, selected:false, editing:false}"
                }
                "TreeViewDelegate" => {
                    ", {treeView: null, model: {}, row: 0, current:false, selected:false, editing:false, depth:0, expanded:false, hasChildren:false, isTreeNode:true}"
                }
                n if n.ends_with("HeaderViewDelegate") => {
                    ", {headerView:null, tableView:null, model:{}, current:false, selected:false, editing:false}"
                }
                _ => "",
            };
            let qml = format!(
                r#"import QtQuick
import {uri} as Probe
Item {{
    id: root
    property bool done: false
    property bool armed: false
    property bool gone: false
    property Component factory: Component {{
        Probe.{name} {{
            onObjectNameChanged: if (root.armed) destroy()
            Component.onDestruction: root.gone = true
        }}
    }}
    Component.onCompleted: {{
        let child = factory.createObject(root{initial})
        if (!child) {{ console.log("unavailable"); done = true; return }}
{assignments}        root.armed = true
        child.objectName = "leave"
        report.start()
    }}
    Timer {{
        id: report
        interval: 30
        onTriggered: {{ console.log("finished", root.gone); root.done = true }}
    }}
}}
"#
            );
            fs::write(dir.join(format!("{}_{name}.qml", uri.replace('.', "_"))), qml)?;
        }
    }
    e.shut_down();
    Ok(())
}
