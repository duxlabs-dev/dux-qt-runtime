//! Objects of our own that peers call.

use rune_dbus::{DecodeBody, EncodeBody, EncodedBody, Error, Message, MessageFlags, MethodError};

use super::{Bus, State, Value};

/// A method call that wants an answer, now or later.
#[derive(Clone, Debug)]
pub(crate) struct Call {
    pub sender: String,
    serial: u32,
    wants_reply: bool,
}

pub(crate) enum Answer {
    Reply(EncodedBody),
    Error(MethodError),
    /// The service answers with [`Bus::reply`] when it knows.
    Later,
}

/// Answers with values, or with an error if they can't be sent.
pub(crate) fn answer<B: EncodeBody>(body: &B) -> Answer {
    match EncodedBody::encode(body) {
        Ok(body) => Answer::Reply(body),
        Err(error) => Answer::Error(error.into()),
    }
}

pub(crate) struct Interface<S> {
    pub name: &'static str,
    /// The members, as in the XML that `Introspect` gives.
    pub xml: &'static str,
    /// Methods and the signature of what they take.
    pub methods: &'static [(&'static str, &'static str)],
    pub call: fn(&mut S, &mut Bus<S>, &str, &Call, &Message) -> Answer,
    pub properties: &'static [&'static str],
    pub get: fn(&S, &str) -> Value,
}

impl<S> Clone for Interface<S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S> Copy for Interface<S> {}

const COMMON_XML: &str = r#"
  <interface name="org.freedesktop.DBus.Properties">
    <method name="Get">
      <arg name="interface_name" type="s" direction="in"/>
      <arg name="property_name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="Set">
      <arg name="interface_name" type="s" direction="in"/>
      <arg name="property_name" type="s" direction="in"/>
      <arg name="value" type="v" direction="in"/>
    </method>
    <method name="GetAll">
      <arg name="interface_name" type="s" direction="in"/>
      <arg name="values" type="a{sv}" direction="out"/>
    </method>
    <signal name="PropertiesChanged">
      <arg name="interface_name" type="s"/>
      <arg name="changed_properties" type="a{sv}"/>
      <arg name="invalidated_properties" type="as"/>
    </signal>
  </interface>
  <interface name="org.freedesktop.DBus.Introspectable">
    <method name="Introspect">
      <arg name="xml_data" type="s" direction="out"/>
    </method>
  </interface>
  <interface name="org.freedesktop.DBus.Peer">
    <method name="Ping"/>
    <method name="GetMachineId">
      <arg name="machine_uuid" type="s" direction="out"/>
    </method>
  </interface>
"#;

impl<S: State> Bus<S> {
    pub fn export(&mut self, path: &str, interface: Interface<S>) {
        self.interfaces.push((path.into(), interface));
    }

    /// Answers a call that was put off.
    pub fn reply<B: EncodeBody>(&mut self, call: &Call, body: &B) {
        self.send_answer(call, answer(body));
    }

    pub fn reply_error(&mut self, call: &Call, error: MethodError) {
        self.send_answer(call, Answer::Error(error));
    }

    fn send_answer(&mut self, call: &Call, answer: Answer) {
        if !call.wants_reply || matches!(answer, Answer::Later) {
            return;
        }
        let serial = self.next_serial();
        let message = match answer {
            Answer::Reply(body) => Ok(Message::method_return_encoded(serial, call.serial, Some(&call.sender), body)),
            Answer::Error(error) => {
                Message::error_reply(serial, call.serial, Some(&call.sender), &error.name, &error.message)
            }
            Answer::Later => return,
        };
        self.send(message);
    }

    pub(super) fn dispatch_call(&mut self, state: &mut S, message: &Message) {
        let call = Call {
            sender: message.header.sender.clone().unwrap_or_default(),
            serial: message.header.serial,
            wants_reply: !message.header.flags.contains(MessageFlags::NO_REPLY_EXPECTED),
        };
        let answer = self.answer_call(state, &call, message);
        self.send_answer(&call, answer);
    }

    fn answer_call(&mut self, state: &mut S, call: &Call, message: &Message) -> Answer {
        let path = message.header.path.as_ref().map_or("/", |path| path.as_str());
        let member = message.header.member.as_deref().unwrap_or_default();
        let interface = message.header.interface.as_deref();
        let signature = message.header.signature.as_str();
        let ours: Vec<_> = self.interfaces.iter().filter(|(at, _)| **at == *path).map(|(_, i)| *i).collect();

        match interface {
            Some("org.freedesktop.DBus.Peer") => {
                return match member {
                    "Ping" => answer(&()),
                    "GetMachineId" => match std::fs::read_to_string("/etc/machine-id") {
                        Ok(id) => answer(&(id.trim(),)),
                        Err(error) => Answer::Error(MethodError::failed(error.to_string())),
                    },
                    _ => no_method(message),
                };
            }
            Some("org.freedesktop.DBus.Introspectable") if member == "Introspect" => {
                return answer(&(self.introspect(path, &ours),));
            }
            _ => {}
        }
        if ours.is_empty() {
            return Answer::Error(MethodError::unknown_object(format!("No such object path '{path}'")));
        }
        if interface == Some("org.freedesktop.DBus.Properties") {
            return properties_call(state, &ours, member, message).unwrap_or_else(Answer::Error);
        }
        let found = ours
            .iter()
            .filter(|i| interface.is_none_or(|name| name == i.name))
            .find(|i| i.methods.iter().any(|(name, takes)| *name == member && *takes == signature));
        match found {
            Some(interface) => (interface.call)(state, self, member, call, message),
            None => no_method(message),
        }
    }

    fn introspect(&self, path: &str, interfaces: &[Interface<S>]) -> String {
        let mut xml = String::from(
            "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\"\n\
             \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n<node>\n",
        );
        for interface in interfaces {
            xml += &format!("  <interface name=\"{}\">{}</interface>\n", interface.name, interface.xml);
        }
        if !interfaces.is_empty() {
            xml += COMMON_XML.trim_start_matches('\n');
        }
        let prefix = if path == "/" { "/".to_owned() } else { format!("{path}/") };
        let mut children: Vec<_> = self
            .interfaces
            .iter()
            .filter_map(|(at, _)| at.strip_prefix(&prefix)?.split('/').next())
            .filter(|child| !child.is_empty())
            .collect();
        children.sort_unstable();
        children.dedup();
        for child in children {
            xml += &format!("  <node name=\"{child}\"/>\n");
        }
        xml + "</node>\n"
    }
}

fn no_method(message: &Message) -> Answer {
    let header = &message.header;
    Answer::Error(MethodError::unknown_method(format!(
        "No such method '{}' in interface '{}' at object path '{}' (signature '{}')",
        header.member.as_deref().unwrap_or_default(),
        header.interface.as_deref().unwrap_or_default(),
        header.path.as_ref().map_or("", |path| path.as_str()),
        header.signature.as_str(),
    )))
}

fn properties_call<S>(
    state: &S,
    interfaces: &[Interface<S>],
    member: &str,
    message: &Message,
) -> Result<Answer, MethodError> {
    let find = |name: &str| {
        interfaces
            .iter()
            .find(|i| i.name == name)
            .ok_or_else(|| MethodError::unknown_interface(format!("Interface {name} was not found")))
    };
    let property = |interface: &Interface<S>, name: &str| {
        if interface.properties.contains(&name) {
            Ok(())
        } else {
            let text = format!("Property {}.{name} was not found", interface.name);
            Err(MethodError::unknown_property(text))
        }
    };
    match member {
        "Get" => {
            let (name, key) = arguments::<(String, String)>(message)?;
            let interface = find(&name)?;
            property(interface, &key)?;
            Ok(answer(&((interface.get)(state, &key),)))
        }
        "GetAll" => {
            let (name,) = arguments::<(String,)>(message)?;
            let interface = find(&name)?;
            let all: std::collections::BTreeMap<_, _> =
                interface.properties.iter().map(|key| (*key, (interface.get)(state, key))).collect();
            Ok(answer(&(all,)))
        }
        "Set" => {
            let (name, key, _) = arguments::<(String, String, Value)>(message)?;
            property(find(&name)?, &key)?;
            Err(MethodError::property_read_only(format!("Property {name}.{key} is read-only")))
        }
        _ => Ok(no_method(message)),
    }
}

fn arguments<T: DecodeBody>(message: &Message) -> Result<T, MethodError> {
    message.decode_body::<T>().map_err(|error: Error| MethodError::invalid_args(error.to_string()))
}
