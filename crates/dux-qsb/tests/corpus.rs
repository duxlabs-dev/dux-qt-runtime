use dux_qsb::*;
use std::{fs, path::Path};

#[test]
fn paired_shaders() {
    let Some(dir) = std::env::var_os("DUX_QSB_REF") else {
        eprintln!("Skipping external corpus (set DUX_QSB_REF)");
        return;
    };
    let mut count = 0;
    for repo in ["dux-shell", "dux-qml-common", "dux-calendar"] {
        count += visit(&Path::new(&dir).join(repo));
    }
    assert!(count > 0);
    eprintln!("Checked {count} packs");
}
fn visit(dir: &Path) -> usize {
    let mut count = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let p = entry.path();
        if entry.file_type().unwrap().is_dir() {
            count += visit(&p);
            continue;
        }
        if p.extension().is_none_or(|e| e != "qsb") {
            continue;
        }
        let name = p.file_stem().unwrap();
        let vert = Path::new(name).extension().is_some_and(|e| e == "vert");
        let read = |p: &Path| {
            let bytes = fs::read(p).unwrap();
            let (v, f) = if vert { (Some(bytes.as_slice()), None) } else { (None, Some(bytes.as_slice())) };
            let program = load(v, f).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            (
                uniforms(v, f).unwrap(),
                program.samplers,
                program.uniform_size,
                program.matrix_offset,
                program.opacity_offset,
            )
        };
        let pack = read(&p);
        let source = dir.parent().unwrap().join(if vert { "vert" } else { "frag" }).join(name);
        if source.exists() {
            assert_eq!(pack, read(&source), "{}", p.display());
        } else {
            assert_eq!(pack, read(&dir.join(name)));
        }
        count += 1;
    }
    count
}
