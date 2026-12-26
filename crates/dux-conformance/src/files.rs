use dux_engine::{Error, Source};
use dux_qml::unit::{Op, Unit};
use std::path::Path;
use std::sync::Arc;

pub struct Files(pub Option<std::path::PathBuf>);

/// The path in the address of a file: `/a/b`, and on Windows `/C:/a/b`.
pub fn in_url(path: &Path) -> String {
    let path = path.display().to_string();
    if cfg!(windows) { format!("/{}", path.replace('\\', "/")) } else { path }
}

pub fn url_of(path: &Path) -> String {
    format!("file://{}", in_url(path))
}

impl Files {
    fn path(url: &str) -> &str {
        let url = dux_engine::link::without_query(url);
        let path = url.strip_prefix("file://").unwrap_or(url);
        let drive = cfg!(windows) && path.as_bytes().get(2) == Some(&b':');
        if drive { path.trim_start_matches('/') } else { path }
    }
}

impl Source for Files {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
        let text = std::fs::read_to_string(Self::path(url))
            .map_err(|_| vec![Error::new("No such file or directory").at(&url.into(), Default::default())])?;
        let unit = dux_qml::compile(url, &text).map_err(|e| e.into_iter().map(Error::from).collect::<Vec<_>>())?;
        if std::env::var_os("DUX_CONFORMANCE_VM_ONLY").is_some() {
            // Remove native programs before linking, including on imported singletons
            // and scripts. That also prevents selecting scalar binding shortcuts.
            let mut tree = unit.tree().expect("a freshly compiled unit can be read");
            // `Text.AlignRight` alone is a constant to the linker, as to Qt's compiler, and no code.
            let is_constant = |ops: &[Op]| {
                matches!(ops, [Op::Load(_), Op::Get(_), Op::Return] | [Op::Load(_), Op::Get(_), Op::Get(_), Op::Return])
            };
            for f in &mut tree.functions {
                f.native
                    .take_if(|n| !is_constant(&n.ops) || !n.names.iter().all(|n| n.starts_with(char::is_uppercase)));
            }
            return Ok(Arc::new(Unit::from(&tree)));
        }
        // As from the cache of an earlier start, unless told otherwise.
        let deflated = std::env::var_os("DUX_CONFORMANCE_PLAIN").is_none();
        Ok(Arc::new(deflated.then(|| dux_qml::cache::as_deflated(&unit)).flatten().unwrap_or(unit)))
    }

    fn list(&self, folder: &str) -> Option<Vec<String>> {
        let all = std::fs::read_dir(Self::path(folder)).ok()?;
        Some(all.flatten().filter_map(|f| f.file_name().into_string().ok()).collect())
    }

    fn text(&self, url: &str) -> Option<String> {
        std::fs::read_to_string(Self::path(url)).ok()
    }

    fn module(&self, uri: &str) -> Option<String> {
        let path = self.0.as_ref()?.join(uri.replace('.', "/"));
        path.is_dir().then(|| url_of(&path) + "/")
    }
}
