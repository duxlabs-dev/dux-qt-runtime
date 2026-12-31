//! The properties of a peer's interface, kept up to date.
//!
//! Ported from src/dbus/properties.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::HashMap;
use std::rc::Rc;

use rune_dbus::{Error, fdo};

use super::{Bus, SignalRule, State, SubscriptionId, Target, Value, error_text, is_error};
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::qt::text::quote;

pub(crate) const PROPERTIES: Category = Category::new("quickshell.dbus.properties", Level::Warning);
const INTERFACE: &str = "org.freedesktop.DBus.Properties";

/// A property we want, by the signature it must have.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Prop {
    name: &'static str,
    signature: &'static str,
    required: bool,
    valid: Option<fn(&Value) -> bool>,
}

impl Prop {
    /// Values that `valid` refuses are complained about and not taken.
    pub const fn checked(self, valid: fn(&Value) -> bool) -> Self {
        Self { valid: Some(valid), ..self }
    }
}

pub(crate) const fn required(name: &'static str, signature: &'static str) -> Prop {
    Prop { name, signature, required: true, valid: None }
}

/// One that is not complained about when it is missing.
pub(crate) const fn optional(name: &'static str, signature: &'static str) -> Prop {
    Prop { name, signature, required: false, valid: None }
}

/// What happened to the properties.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PropsEvent {
    /// All of them were read.
    Ready,
    /// They could not be.
    Failed,
    /// The peer sent values for these. They may be the same as before.
    Updated(Vec<&'static str>),
}

type Access<S> = Box<dyn Fn(&mut S) -> Option<&mut Props<S>>>;
type Notify<S> = Box<dyn Fn(&mut S, &mut Bus<S>, PropsEvent)>;

struct Link<S> {
    id: u64,
    access: Access<S>,
    notify: Notify<S>,
}

pub(crate) struct Props<S> {
    pub target: Target,
    wanted: &'static [Prop],
    /// Seen at all, with the last value that was of the right type.
    values: HashMap<&'static str, Option<Value>>,
    ready: bool,
    link: Rc<Link<S>>,
    subscription: SubscriptionId,
}

impl<S: State> Props<S> {
    /// Follows the properties in `wanted` and reads them all. `access` finds what this returns in the state, or None
    /// once it is gone.
    pub fn follow(
        bus: &mut Bus<S>,
        target: Target,
        wanted: &'static [Prop],
        access: impl Fn(&mut S) -> Option<&mut Props<S>> + 'static,
        notify: impl Fn(&mut S, &mut Bus<S>, PropsEvent) + 'static,
    ) -> Self {
        let mut props = Self::unread(bus, target, wanted, access, notify);
        props.read_all(bus);
        props
    }

    /// Follows them without reading them first, for when they come from elsewhere.
    pub fn unread(
        bus: &mut Bus<S>,
        target: Target,
        wanted: &'static [Prop],
        access: impl Fn(&mut S) -> Option<&mut Props<S>> + 'static,
        notify: impl Fn(&mut S, &mut Bus<S>, PropsEvent) + 'static,
    ) -> Self {
        let link = Rc::new(Link { id: bus.next_id(), access: Box::new(access), notify: Box::new(notify) });
        let rule = SignalRule {
            interface: Some(INTERFACE),
            arg0: Some(target.interface.into()),
            ..SignalRule::of(&target, "PropertiesChanged")
        };
        let subscription = bus.subscribe(rule, {
            let link = link.clone();
            move |state, bus, message| {
                if let Ok((_, changed, invalidated)) =
                    message.decode_body::<(String, HashMap<String, Value>, Vec<String>)>()
                    && let Some(props) = link.find(state)
                {
                    for name in &invalidated {
                        if let Some(prop) = props.wanted.iter().find(|prop| prop.name == *name) {
                            props.read(bus, prop.name);
                        }
                    }
                    let updated = props.update(changed, &bus.logger);
                    if !updated.is_empty() {
                        (link.notify)(state, bus, PropsEvent::Updated(updated));
                    }
                }
            }
        });
        Self { target, wanted, values: HashMap::new(), ready: false, link, subscription }
    }

    /// Stops following. What is on its way is ignored.
    pub fn close(self, bus: &mut Bus<S>) {
        bus.unsubscribe(self.subscription);
    }

    /// Keep the subscription, but forget the previous owner’s values.
    pub fn reset(&mut self) {
        self.values.clear();
        self.ready = false;
    }

    pub fn read_all(&mut self, bus: &mut Bus<S>) {
        let link = self.link.clone();
        let properties = self.target.with_interface(INTERFACE);
        let target = self.target.clone();
        bus.call_for(
            &properties,
            "GetAll",
            &(self.target.interface,),
            move |state, bus, reply: Result<HashMap<String, Value>, Error>| {
                let Some(props) = link.find(state) else { return };
                match reply {
                    Ok(values) => {
                        props.load(values, &bus.logger);
                        (link.notify)(state, bus, PropsEvent::Ready);
                    }
                    Err(error) => {
                        log!(bus.logger, PROPERTIES, Warning, "Error updating properties of {target} via GetAll");
                        log!(bus.logger, PROPERTIES, Warning, "{}", error_text(&error));
                        (link.notify)(state, bus, PropsEvent::Failed);
                    }
                }
            },
        );
    }

    /// Takes a full set of properties, as GetAll and object managers give.
    pub fn load(&mut self, values: HashMap<String, Value>, logger: &Logger) {
        for prop in self.wanted {
            if prop.required && !values.contains_key(prop.name) {
                log!(logger, PROPERTIES, Warning, "\"{}\" missing from property set for {}", prop.name, self.target);
            }
        }
        self.update(values, logger);
        self.ready = true;
    }

    /// Takes some of them.
    pub fn update(&mut self, mut values: HashMap<String, Value>, logger: &Logger) -> Vec<&'static str> {
        // In the order they are declared in, not the hash map's.
        let updates: Vec<_> = self.wanted.iter().filter_map(|prop| Some((*prop, values.remove(prop.name)?))).collect();
        updates.into_iter().filter_map(|(prop, value)| self.store(&prop, value, logger).then_some(prop.name)).collect()
    }

    fn store(&mut self, prop: &Prop, value: Value, logger: &Logger) -> bool {
        let signature = value.value_signature();
        let matches = signature.as_ref().is_ok_and(|s| s.as_str() == prop.signature);
        let slot = self.values.entry(prop.name).or_default();
        if matches && prop.valid.is_none_or(|valid| valid(&value)) {
            *slot = Some(value);
            return true;
        }
        log!(logger, PROPERTIES, Warning, "Error demarshalling property update for {}:{}", self.target, prop.name);
        if matches {
            log!(logger, PROPERTIES, Warning, "invalid value {value:?}");
        } else {
            let got = signature.map_or_else(|error| error.to_string(), |s| s.to_string());
            log!(logger, PROPERTIES, Warning, "expected signature {} but got {}", quote(prop.signature), quote(&got));
        }
        false
    }

    /// Reads one again, for peers that say that it changed but not to what.
    pub fn read(&self, bus: &mut Bus<S>, name: &'static str) {
        let Some(prop) = self.wanted.iter().find(|prop| prop.name == name).copied() else { return };
        let link = self.link.clone();
        let target = self.target.clone();
        bus.get_property(&self.target, name, move |state, bus, reply| {
            let Some(props) = link.find(state) else { return };
            match reply {
                Ok(value) => {
                    if props.store(&prop, value, &bus.logger) {
                        (link.notify)(state, bus, PropsEvent::Updated(vec![name]));
                    }
                }
                Err(error) if !prop.required && is_error(&error, fdo::ERR_INVALID_ARGS) => {
                    log!(bus.logger, PROPERTIES, Debug, "Error updating non-required property {target}:{name}");
                }
                Err(error) => {
                    log!(bus.logger, PROPERTIES, Warning, "Error updating property {target}:{name}");
                    log!(bus.logger, PROPERTIES, Warning, "{}", error_text(&error));
                }
            }
        });
    }

    pub fn write(&self, bus: &mut Bus<S>, name: &'static str, value: Value) {
        let target = self.target.clone();
        let body = (self.target.interface, name, value);
        bus.call(&self.target.with_interface(INTERFACE), "Set", &body, move |_, bus, reply| {
            if let Err(error) = reply {
                log!(bus.logger, PROPERTIES, Warning, "Error writing property {target}:{name}");
                log!(bus.logger, PROPERTIES, Warning, "{}", error_text(&error));
            }
        });
    }

    /// Writes one unless it is the same, and shows it as written from now on.
    pub fn set(&mut self, bus: &mut Bus<S>, name: &'static str, value: Value) {
        if self.get(name) != Some(&value) {
            self.put(name, value.clone());
            self.write(bus, name, value);
        }
    }

    /// Whether all were read once.
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// Whether the peer has the property, even if its value made no sense.
    pub fn exists(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        debug_assert!(self.wanted.iter().any(|prop| prop.name == name), "{name} is not followed");
        self.values.get(name)?.as_ref()
    }

    pub fn take(&mut self, name: &str) -> Option<Value> {
        self.values.get_mut(name)?.take()
    }

    /// Changes our copy, for signals that carry a value.
    pub fn put(&mut self, name: &'static str, value: Value) {
        self.values.insert(name, Some(value));
    }

    pub fn str(&self, name: &str) -> String {
        self.get(name).and_then(Value::as_str).unwrap_or_default().to_owned()
    }

    /// An object path, empty if there is none.
    pub fn path(&self, name: &str) -> String {
        self.get(name).and_then(Value::as_object_path).map(|path| path.as_str().to_owned()).unwrap_or_default()
    }

    pub fn bool(&self, name: &str) -> bool {
        self.get(name).and_then(Value::as_bool).unwrap_or_default()
    }

    pub fn u32(&self, name: &str) -> u32 {
        self.get(name).and_then(Value::as_u32).unwrap_or_default()
    }

    /// What a peer sends as not a number is zero: it would never equal itself.
    pub fn f64(&self, name: &str) -> f64 {
        self.get(name).and_then(Value::as_f64).filter(|value| !value.is_nan()).unwrap_or_default()
    }

    pub fn strings(&self, name: &str) -> Vec<String> {
        self.get(name).cloned().and_then(|value| value.try_into().ok()).unwrap_or_default()
    }
}

impl<S: State> Bus<S> {
    /// Reads a property of the target's interface once, without following it.
    pub fn get_property(
        &mut self,
        target: &Target,
        name: &str,
        then: impl FnOnce(&mut S, &mut Bus<S>, Result<Value, Error>) + 'static,
    ) {
        self.call_for(&target.with_interface(INTERFACE), "Get", &(target.interface, name), then);
    }
}

impl<S: State> Link<S> {
    /// Ours, not one that took its place since.
    fn find<'a>(&self, state: &'a mut S) -> Option<&'a mut Props<S>> {
        (self.access)(state).filter(|props| props.link.id == self.id)
    }
}
