//! What other programs of the desktop do for us: tray icons, file dialogs, the colour scheme and links.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use dux_scene::{AppEvent, FileDialog, FileDialogKind, MenuItem, Pixels, TrayEvent, TrayIcon};
use dux_services::env::Env;
use dux_services::log::Logger;
use dux_services::portal::{Choose, FileRequest, Portal, PortalEvent};
use dux_services::status_item::{MenuNode, Picture, StatusItem, StatusItemEvent, StatusItemSpec};
use rune_wayland::xdg::foreign::zv2::client::zxdg_exported_v2::{self, ZxdgExportedV2};
use rune_wayland::{Connection, Dispatch, QueueHandle};

use super::link::State;
use super::{Later, RunePlatform, activation, role};

type Chosen = Box<dyn FnOnce(Option<Vec<PathBuf>>)>;

struct Dialog {
    done: Chosen,
    /// Until its window has a name that the portal knows it by.
    waiting: Option<FileRequest>,
    exported: Option<ZxdgExportedV2>,
}

#[derive(Default)]
pub(crate) struct Services {
    logger: OnceCell<Logger>,
    portal: OnceCell<Portal>,
    watched: Cell<bool>,
    dark: Cell<Option<bool>>,
    trays: RefCell<BTreeMap<u64, StatusItem>>,
    dialogs: RefCell<BTreeMap<u64, Dialog>>,
    next: Cell<u64>,
}

impl RunePlatform {
    fn logger(&self) -> &Logger {
        self.services.logger.get_or_init(|| {
            let logger = Logger::new(&Env::current(), Default::default());
            logger.end_files();
            logger
        })
    }

    fn portal(&self) -> &Portal {
        self.services.portal.get_or_init(|| Portal::new(&Env::current(), self.logger(), self.wake.waker()))
    }

    /// Unknown until the portal answers. The first call starts the watch.
    pub(super) fn dark(&self) -> Option<bool> {
        if !self.services.watched.replace(true) {
            self.portal().watch_dark();
        }
        self.services.dark.get()
    }

    pub(super) fn set_tray(&self, id: u64, icon: Option<TrayIcon>) {
        let mut trays = self.services.trays.borrow_mut();
        let Some(icon) = icon else {
            trays.remove(&id);
            return;
        };
        let spec = StatusItemSpec {
            title: icon.name.clone(),
            id: icon.name,
            tooltip: icon.tooltip,
            icon: icon.icon.as_deref().map(picture),
            menu: icon.menu.into_iter().map(node).collect(),
        };
        if let Some(shown) = trays.get(&id) {
            return shown.set(spec);
        }
        trays.insert(id, StatusItem::new(spec, &Env::current(), self.logger(), self.wake.waker()));
    }

    pub(super) fn open_dialog(&self, mut spec: FileDialog, done: Chosen) {
        // The portal starts with the first.
        let first = spec.filter.min(spec.filters.len());
        spec.filters.rotate_left(first);
        let id = self.services.next.get();
        self.services.next.set(id + 1);
        let request = FileRequest {
            choose: match spec.kind {
                FileDialogKind::Open => Choose::File,
                FileDialogKind::OpenMany => Choose::Files,
                FileDialogKind::Save => Choose::Destination,
                FileDialogKind::Folder => Choose::Folder,
            },
            title: spec.title,
            parent: String::new(),
            folder: spec.folder,
            name: spec.name,
            filters: spec.filters,
        };
        // Only toplevels can be exported: anything else is a protocol error.
        let toplevel = |w| role::chain(w).find(|w| w.top(|_| ()).is_some());
        let given = spec.parent.and_then(|w| self.window(w.id())).and_then(toplevel);
        let window = given.or_else(|| self.typed_into().and_then(toplevel));
        let exported = self
            .link()
            .zip(window.and_then(|w| w.surface()))
            .and_then(|(link, surface)| Some(link.exporter.as_ref()?.export_toplevel(&surface, &link.qh, id)));
        let waiting = if exported.is_some() {
            Some(request)
        } else {
            self.portal().choose_files(id, request);
            None
        };
        self.services.dialogs.borrow_mut().insert(id, Dialog { done, waiting, exported });
    }

    fn dialog_exported(&self, id: u64, handle: &str) {
        let waiting = self.services.dialogs.borrow_mut().get_mut(&id).and_then(|d| d.waiting.take());
        if let Some(request) = waiting {
            self.portal().choose_files(id, FileRequest { parent: format!("wayland:{handle}"), ..request });
        }
    }

    /// Passes on what the services said since the last time.
    pub(super) fn hear_services(&self) {
        for event in self.services.portal.get().into_iter().flat_map(Portal::drain) {
            match event {
                PortalEvent::Dark(dark) if self.services.dark.replace(dark) != dark => {
                    self.app_event(AppEvent::ColorSchemeChanged);
                }
                PortalEvent::Dark(_) => {}
                PortalEvent::Files(id, files) => {
                    let Some(dialog) = self.services.dialogs.borrow_mut().remove(&id) else { continue };
                    if let Some(e) = dialog.exported {
                        e.destroy();
                    }
                    self.later(Later::Call(Box::new(move || (dialog.done)(files))));
                }
            }
        }
        for (&id, icon) in &*self.services.trays.borrow() {
            for event in icon.drain() {
                let event = match event {
                    StatusItemEvent::Activated => TrayEvent::Activated,
                    StatusItemEvent::MiddleClicked => TrayEvent::MiddleClicked,
                    StatusItemEvent::MenuRequested => TrayEvent::MenuRequested,
                    StatusItemEvent::Chosen(item) => {
                        self.app_event(AppEvent::Menu { id, item: Some(item) });
                        continue;
                    }
                    StatusItemEvent::ActivationToken(token) => {
                        self.tokens.give(token);
                        continue;
                    }
                };
                self.app_event(AppEvent::Tray { id, event });
            }
        }
    }

    /// As Qt, with the program that the desktop has for it.
    pub(super) fn open_link(&self, url: &str) -> bool {
        const OPENER: &str = "xdg-open";
        let path = std::env::var_os("PATH").unwrap_or_default();
        let Some(program) = std::env::split_paths(&path).map(|d| d.join(OPENER)).find(|p| p.is_file()) else {
            self.complain(&format!("can't open links without {OPENER}"));
            return false;
        };
        let mut command = Command::new(program);
        command.arg(encoded(url)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
        activation::token(
            self,
            Box::new(move |token| {
                match token {
                    Some(token) => command.env("XDG_ACTIVATION_TOKEN", token),
                    // Ours was for us.
                    None => command.env_remove("XDG_ACTIVATION_TOKEN"),
                };
                // Somebody has to wait for it, or it stays around as a zombie.
                std::thread::spawn(move || {
                    if let Err(e) = command.status() {
                        eprintln!("dux-rune: can't open a link with {OPENER}: {e}");
                    }
                });
            }),
        );
        true
    }

    pub(super) fn ring(&self) {
        let surface = self.typed_into().and_then(|w| w.surface());
        if let Some(bell) = self.link().as_ref().and_then(|l| l.bell.as_ref()) {
            bell.ring(surface.as_ref());
        }
    }
}

impl Dispatch<ZxdgExportedV2, u64> for State {
    fn event(
        state: &mut Self,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        dialog: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            state.platform.dialog_exported(*dialog, &handle);
        }
    }
}

fn picture(p: &Pixels) -> Picture {
    let straight =
        |c: u8, a: u8| (u32::from(c) * 255 + u32::from(a) / 2).checked_div(a.into()).unwrap_or(0).min(255) as u8;
    let argb = p
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[3], straight(p[0], p[3]), straight(p[1], p[3]), straight(p[2], p[3])]);
    Picture { width: p.width, height: p.height, argb: argb.collect() }
}

fn node(item: MenuItem) -> MenuNode {
    match item {
        MenuItem::Separator => MenuNode { separator: true, ..MenuNode::default() },
        MenuItem::Action { id, text, enabled, checked, shortcut, children } => {
            let children = children.into_iter().map(node).collect();
            MenuNode { id, separator: false, text, enabled, checked, shortcut, children }
        }
    }
}

fn encoded(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for b in url.bytes() {
        if b.is_ascii_graphic() {
            out.push(b.into());
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_lose_their_premultiplication() {
        let p = Pixels { width: 3, height: 1, rgba: vec![128, 64, 0, 128, 0, 0, 0, 0, 1, 2, 3, 255].into() };
        assert_eq!(picture(&p).argb, [128, 255, 128, 0, 0, 0, 0, 0, 255, 1, 2, 3]);
    }

    #[test]
    fn links_are_encoded_once() {
        assert_eq!(encoded("https://a.b/ä c%20d?e=f&g#h"), "https://a.b/%C3%A4%20c%20d?e=f&g#h");
    }
}
