//! What every service shares: events go through a channel, and the owner is woken to drain it.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Called from any thread when events are waiting. It must not call back into the service.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

pub fn noop_waker() -> Waker {
    Arc::new(|| {})
}

/// A panic elsewhere must not end a service.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct EventSender<E> {
    sender: Sender<E>,
    waker: Waker,
}

impl<E> Clone for EventSender<E> {
    fn clone(&self) -> Self {
        Self { sender: self.sender.clone(), waker: self.waker.clone() }
    }
}

impl<E> EventSender<E> {
    /// False once the owner is gone.
    pub fn send(&self, event: E) -> bool {
        let sent = self.sender.send(event).is_ok();
        if sent {
            (self.waker)();
        }
        sent
    }
}

pub(crate) fn channel<E>(waker: Waker) -> (EventSender<E>, Receiver<E>) {
    let (sender, receiver) = mpsc::channel();
    (EventSender { sender, waker }, receiver)
}

/// What `observed!` declares.
#[cfg(target_os = "linux")]
pub trait Observed: Clone {
    type Change: Clone;
    fn changes_to(&self, other: &Self) -> Vec<Self::Change>;
    fn apply(&mut self, change: Self::Change);
}

/// Declares what a service knows about something, and the change of each part of it as an event. The events are named
/// after the C++ runtime's properties.
///
/// `State::changes_to` gives what differs in another state, and `State::apply` brings a copy up to date with it.
#[cfg(target_os = "linux")]
macro_rules! observed {
    (
        $(#[$meta:meta])*
        pub struct $State:ident / $Change:ident {
            $($(#[$field_meta:meta])* $field:ident / $Variant:ident: $type:ty = $default:expr,)*
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $State {
            $($(#[$field_meta])* pub $field: $type,)*
        }

        impl Default for $State {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }

        #[doc = concat!("A part of [`", stringify!($State), "`] that changed, and what it is now.")]
        #[derive(Clone, Debug, PartialEq)]
        pub enum $Change {
            $($(#[$field_meta])* $Variant($type),)*
        }

        impl $State {
            /// What has to change for this to become `other`, in the order of the fields.
            pub fn changes_to(&self, other: &Self) -> Vec<$Change> {
                let mut changes = Vec::new();
                $(if self.$field != other.$field {
                    changes.push($Change::$Variant(other.$field.clone()));
                })*
                changes
            }

            pub fn apply(&mut self, change: $Change) {
                match change {
                    $($Change::$Variant(value) => self.$field = value,)*
                }
            }
        }

        impl $crate::service::Observed for $State {
            type Change = $Change;

            fn changes_to(&self, other: &Self) -> Vec<$Change> {
                self.changes_to(other)
            }

            fn apply(&mut self, change: $Change) {
                self.apply(change);
            }
        }
    };
}
#[cfg(target_os = "linux")]
pub(crate) use observed;

/// Declares an enumeration that is a number in QML, with the name of each value as the C++ runtime's `toString` gives
/// it.
#[cfg(target_os = "linux")]
macro_rules! named_enum {
    (
        $(#[$meta:meta])*
        pub enum $Name:ident: $repr:ty {
            $($(#[$variant_meta:meta])* $Variant:ident = $value:literal => $text:literal,)*
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr($repr)]
        pub enum $Name {
            $($(#[$variant_meta])* $Variant = $value,)*
        }

        impl $Name {
            pub const ALL: &[Self] = &[$(Self::$Variant,)*];

            pub fn from_number(number: i64) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| *value as i64 == number)
            }

            pub fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| value.name() == name)
            }

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$Variant => $text,)*
                }
            }
        }

        impl std::fmt::Display for $Name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.name())
            }
        }
    };
}
#[cfg(target_os = "linux")]
pub(crate) use named_enum;
