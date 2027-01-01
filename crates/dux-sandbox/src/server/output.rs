//! The screens a worker knows of.

use rune_wayland::__bindings::all::{wl_output, wl_registry, wl_surface};

use super::objects::{OUTPUT_VERSION, Object};
use super::{Done, Server};
use crate::window::{Key, Screen};

pub struct Output {
    /// Of the global.
    pub name: u32,
    pub screen: Screen,
}

impl Output {
    pub fn object(&self) -> Object {
        Object::Output(self.name)
    }
}

impl Server {
    /// One for each screen for a worker that may put windows on them. The others get one that says nothing of the real ones.
    pub(super) fn offer_screens(&mut self, mut screens: Vec<Screen>) {
        if !self.layer_surfaces {
            let (position, size) = ((0, 0), (1920, 1080));
            screens = vec![Screen { name: "sandbox".into(), position, size, scale: 1.0, refresh: 60000 }];
        }
        let mut before = std::mem::take(&mut self.outputs);
        let mut new = Vec::new();
        for screen in screens {
            match before.iter().position(|output| output.screen.name == screen.name) {
                Some(at) => {
                    let mut output = before.remove(at);
                    let changed = output.screen != screen;
                    output.screen = screen;
                    if changed {
                        for (id, version) in self.objects.all(output.object()) {
                            self.describe(id, version, &output, false);
                        }
                    }
                    self.outputs.push(output);
                }
                None => {
                    new.push(self.next_output);
                    self.outputs.push(Output { name: self.next_output, screen });
                    self.next_output += 1;
                }
            }
        }
        for (registry, _) in self.objects.all(Object::Registry) {
            for output in &before {
                self.out.event(registry, wl_registry::EVT_GLOBAL_REMOVE_OPCODE).uint(output.name).done();
            }
            for name in &new {
                self.offer(registry, *name, OUTPUT_VERSION, Object::Output(*name));
            }
        }
        self.close_lost_layers();
    }

    pub(super) fn output_bound(&mut self, id: u32, version: u32, name: u32) {
        let Some(at) = self.outputs.iter().position(|output| output.name == name) else { return };
        let output = self.outputs.swap_remove(at);
        self.describe(id, version, &output, true);
        self.outputs.push(output);
        let last = self.outputs.len() - 1;
        self.outputs.swap(at, last);
    }

    fn describe(&mut self, id: u32, version: u32, output: &Output, new: bool) {
        // In the pixels windows are laid out in, at a scale of one: the scale a surface draws at is told to the surface.
        let Screen { name, position, size, refresh, .. } = &output.screen;
        let subpixel = u32::from(wl_output::Subpixel::Unknown) as i32;
        let geometry = self.out.event(id, wl_output::EVT_GEOMETRY_OPCODE).int(position.0).int(position.1);
        geometry.int(0).int(0).int(subpixel).text("dux").text(name).int(0).done();
        let mode = u32::from(wl_output::Mode::Current) | u32::from(wl_output::Mode::Preferred);
        let event = self.out.event(id, wl_output::EVT_MODE_OPCODE).uint(mode);
        event.int(size.0).int(size.1).int(*refresh).done();
        if version >= wl_output::EVT_SCALE_SINCE {
            self.out.event(id, wl_output::EVT_SCALE_OPCODE).int(1).done();
        }
        // Told once for an object: it never has another one.
        if new && version >= wl_output::EVT_NAME_SINCE {
            self.out.event(id, wl_output::EVT_NAME_OPCODE).text(name).done();
            let description = if self.layer_surfaces { name } else { "Sandbox output" };
            self.out.event(id, wl_output::EVT_DESCRIPTION_OPCODE).text(description).done();
        }
        if version >= wl_output::EVT_DONE_SINCE {
            self.out.event(id, wl_output::EVT_DONE_OPCODE).done();
        }
    }

    /// The surface is on the screen with this name, or on any.
    pub(super) fn enter(&mut self, key: Key, screen: Option<&str>) -> Done {
        let named = self.outputs.iter().find(|output| Some(output.screen.name.as_str()) == screen);
        let Some(name) = named.or(self.outputs.first()).map(|output| output.name) else { return Ok(()) };
        let known = |name| self.outputs.iter().any(|output| output.name == name);
        let Some(surface) = self.surfaces.get_mut(&key).filter(|surface| surface.output != Some(name)) else {
            return Ok(());
        };
        let before = surface.output.replace(name).filter(|name| known(*name));
        for (name, opcode) in [(before, wl_surface::EVT_LEAVE_OPCODE), (Some(name), wl_surface::EVT_ENTER_OPCODE)] {
            let Some(name) = name else { continue };
            for (output, _) in self.objects.all(Object::Output(name)) {
                self.out.event(surface.id, opcode).uint(output).done();
            }
        }
        Ok(())
    }
}
