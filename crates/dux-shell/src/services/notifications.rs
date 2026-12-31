// Ported from src/services/notifications of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.Services.Notifications",
        &[],
        &[
            ("NotificationUrgency", &NOTIFICATION_URGENCY),
            ("NotificationCloseReason", &NOTIFICATION_CLOSE_REASON),
            ("Notification", &NOTIFICATION),
            ("NotificationAction", &NOTIFICATION_ACTION),
            ("NotificationServer", &NOTIFICATION_SERVER),
        ],
    );
}

class! {
    NOTIFICATION_URGENCY "NotificationUrgency", mod notification_urgency {
        qt: "qs::service::notifications::NotificationUrgency";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Low",
                1 => "Normal",
                2 => "Critical",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Low = 0,
                Normal = 1,
                Critical = 2,
            }
        }
    }
}

class! {
    NOTIFICATION_CLOSE_REASON "NotificationCloseReason", mod notification_close_reason {
        qt: "qs::service::notifications::NotificationCloseReason";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                1 => "Expired",
                2 => "Dismissed",
                3 => "CloseRequested",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Expired = 1,
                Dismissed = 2,
                CloseRequested = 3,
            }
        }
    }
}

class! {
    pub(crate) NOTIFICATION "Notification", mod notification {
        qt: "qs::service::notifications::Notification";
        kind: Kind::Abstract("Notifications must be acquired from a NotificationServer");
        state: |_| Rc::new(Notice);
        props {
            ID "id": Ty::Int, flag::READONLY;
            TRACKED "tracked": Ty::Bool;
            LAST_GENERATION "lastGeneration": Ty::Bool, flag::READONLY;
            EXPIRE_TIMEOUT "expireTimeout": Ty::Real, flag::READONLY;
            APP_NAME "appName": Ty::String, flag::READONLY;
            APP_ICON "appIcon": Ty::String, flag::READONLY;
            SUMMARY "summary": Ty::String, flag::READONLY;
            BODY "body": Ty::String, flag::READONLY;
            URGENCY "urgency": Ty::Enum("Enum"), flag::READONLY;
            ACTIONS "actions": Ty::Array, flag::READONLY;
            HAS_ACTION_ICONS "hasActionIcons": Ty::Bool, flag::READONLY;
            RESIDENT "resident": Ty::Bool, flag::READONLY;
            TRANSIENT "transient": Ty::Bool, flag::READONLY;
            DESKTOP_ENTRY "desktopEntry": Ty::String, flag::READONLY;
            IMAGE "image": Ty::String, flag::READONLY;
            HAS_INLINE_REPLY "hasInlineReply": Ty::Bool, flag::READONLY;
            INLINE_REPLY_PLACEHOLDER "inlineReplyPlaceholder": Ty::String, flag::READONLY;
            HINTS "hints": Ty::Var, flag::READONLY;
        }
        signals {
            CLOSED "closed"("reason");
        }
        methods {
            "expire" => |o, a| command!(o, a, dux_services::notifications::NotificationServer, |s| {
                s.expire(o.num(notification::ID) as u32);
            });
            "dismiss" => |o, a| command!(o, a, dux_services::notifications::NotificationServer, |s| {
                s.dismiss(o.num(notification::ID) as u32);
            });
            "sendInlineReply" => |o, a| command!(o, a, dux_services::notifications::NotificationServer, |s| {
                s.send_inline_reply(o.num(notification::ID) as u32, &arg(a, 0).to_string());
            });
        }
    }
}

class! {
    NOTIFICATION_ACTION "NotificationAction", mod notification_action {
        qt: "qs::service::notifications::NotificationAction";
        kind: Kind::Abstract("NotificationActions must be acquired from a Notification");
        props {
            IDENTIFIER "identifier": Ty::String, flag::READONLY;
            TEXT "text": Ty::String, flag::READONLY;
        }
        methods {
            "invoke" => |o, a| command!(o, a, dux_services::notifications::NotificationServer, |s| {
                if let Some(n) = o.parent() {
                    let id = n.num(notification::ID) as u32;
                    let action = s.begin_action(id, &o.string(notification_action::IDENTIFIER));
                    crate::activation_token(o.engine(), move |token| action.complete(token.as_deref()));
                }
            });
        }
    }
}

class! {
    NOTIFICATION_SERVER "NotificationServer", mod notification_server {
        qt: "qs::service::notifications::NotificationServerQml";
        state: |_| Rc::new(Server);
        props {
            KEEP_ON_RELOAD "keepOnReload": Ty::Bool => Def::Bool(true);
            PERSISTENCE_SUPPORTED "persistenceSupported": Ty::Bool;
            BODY_SUPPORTED "bodySupported": Ty::Bool => Def::Bool(true);
            BODY_MARKUP_SUPPORTED "bodyMarkupSupported": Ty::Bool;
            BODY_HYPERLINKS_SUPPORTED "bodyHyperlinksSupported": Ty::Bool;
            BODY_IMAGES_SUPPORTED "bodyImagesSupported": Ty::Bool;
            ACTIONS_SUPPORTED "actionsSupported": Ty::Bool;
            ACTION_ICONS_SUPPORTED "actionIconsSupported": Ty::Bool;
            IMAGE_SUPPORTED "imageSupported": Ty::Bool;
            INLINE_REPLY_SUPPORTED "inlineReplySupported": Ty::Bool;
            TRACKED_NOTIFICATIONS "trackedNotifications": Ty::Object("ObjectModel"), flag::READONLY;
            EXTRA_HINTS "extraHints": Ty::Array;
        }
        signals {
            NOTIFICATION "notification"("notification");
        }
    }
}
struct Server;
impl Native for Server {
    fn begin(&self, o: &Obj) {
        model(o, notification_server::TRACKED_NOTIFICATIONS)
    }
    #[cfg(target_os = "linux")]
    fn complete(&self, o: &Obj) {
        o.engine().provide(Rc::new(Owner(o.downgrade())));
        crate::reload::after(o, linux::start)
    }
    #[cfg(target_os = "linux")]
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if o.is_complete()
            && slot != notification_server::KEEP_ON_RELOAD
            && slot != notification_server::TRACKED_NOTIFICATIONS
            && let Some(server) = o.engine().provided::<dux_services::notifications::NotificationServer>()
        {
            server.set_support(linux::support(o));
        }
    }
}
struct Notice;
impl Native for Notice {
    #[cfg(target_os = "linux")]
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == notification::TRACKED
            && !o.flag(slot)
            && let Some(server) = o.engine().provided::<dux_services::notifications::NotificationServer>()
        {
            server.dismiss(o.num(notification::ID) as u32);
        }
    }
}
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use dux_services::notifications as api;

    pub(super) fn support(o: &Obj) -> api::Support {
        use notification_server::*;
        api::Support {
            persistence: o.flag(PERSISTENCE_SUPPORTED),
            body: o.flag(BODY_SUPPORTED),
            body_markup: o.flag(BODY_MARKUP_SUPPORTED),
            body_hyperlinks: o.flag(BODY_HYPERLINKS_SUPPORTED),
            body_images: o.flag(BODY_IMAGES_SUPPORTED),
            actions: o.flag(ACTIONS_SUPPORTED),
            action_icons: o.flag(ACTION_ICONS_SUPPORTED),
            image: o.flag(IMAGE_SUPPORTED),
            inline_reply: o.flag(INLINE_REPLY_SUPPORTED),
            extra_hints: values(o, &o.get(EXTRA_HINTS)).iter().map(Value::to_string).collect(),
        }
    }
    pub(super) fn start(o: &Obj) {
        let (env, log) = environment(o);
        let e = o.engine();
        let server = if let Some(server) = e.provided::<api::NotificationServer>() {
            server.set_support(support(o));
            server.switch_generation(o.flag(notification_server::KEEP_ON_RELOAD));
            server
        } else {
            let (x, y, z) = dux_services::debuginfo::VERSION;
            Rc::new(api::NotificationServer::start(&env, &log, e.waker(), support(o), &format!("{x}.{y}.{z}")))
        };
        listen!(o, api::NotificationServer, server, receive);
    }
    #[derive(Default)]
    struct Notices(Objects<u32>);
    fn receive(o: &Obj, event: api::NotificationEvent) {
        use api::NotificationEvent::*;
        use notification_server::TRACKED_NOTIFICATIONS;
        let index = o.engine().provided_or(Notices::default);
        let Some(service) = o.engine().provided::<api::NotificationServer>() else { return };
        match event {
            Notification { id, notification, last_generation } => {
                let n = child(o, &NOTIFICATION);
                n.set(notification::ID, id);
                n.set(notification::LAST_GENERATION, last_generation);
                fill_notification(&n, *notification);
                o.emit(notification_server::NOTIFICATION, &[n.clone().into()]);
                if n.flag(notification::TRACKED) {
                    index.0.insert(id, &n);
                    append(o, TRACKED_NOTIFICATIONS, &n);
                } else {
                    service.dismiss(id);
                    n.destroy_later();
                }
            }
            Changed(id, c) => {
                if let Some(n) = index.0.get(&id) {
                    change_notification(&n, c)
                }
            }
            Closed(id, reason) => {
                if let Some(n) = index.0.take(&id) {
                    publish(&n, notification::TRACKED, false);
                    n.emit(notification::CLOSED, &[(reason as i32).into()]);
                    remove(o, TRACKED_NOTIFICATIONS, &n);
                    crate::retainable::destroy(&n)
                }
            }
        }
    }
    fn image(o: &Obj, v: api::NotificationImage) {
        if !matches!(v, api::NotificationImage::Pixels(_)) {
            pictures::clear(o, notification::IMAGE);
        }
        let url = match v {
            api::NotificationImage::None => String::new(),
            api::NotificationImage::Url(s) => s,
            api::NotificationImage::Pixels(p) => pictures::pixels(o, notification::IMAGE, &p),
        };
        publish(o, notification::IMAGE, url);
    }
    fn actions(o: &Obj, v: Vec<api::Action>) {
        use notification_action::{IDENTIFIER, TEXT};
        let old = values(o, &o.get(notification::ACTIONS));
        let mut list = Vec::with_capacity(v.len());
        // The original keeps an action at the same index alive when only its label changes.
        for (i, action) in v.into_iter().enumerate() {
            let item = old
                .get(i)
                .and_then(Value::as_object)
                .filter(|o| *o.get(IDENTIFIER).text() == action.identifier)
                .unwrap_or_else(|| {
                    let item = child(o, &NOTIFICATION_ACTION);
                    item.set(IDENTIFIER, action.identifier);
                    item
                });
            item.set(TEXT, action.text);
            list.push(Value::from(item));
        }
        let removed = old
            .iter()
            .enumerate()
            .filter(|(i, a)| list.get(*i).is_none_or(|b| !a.same(b)))
            .filter_map(|(_, a)| a.as_object())
            .collect::<Vec<_>>();
        if old.len() != list.len() || !removed.is_empty() {
            publish(o, notification::ACTIONS, list);
            for item in removed {
                item.destroy_later()
            }
        }
    }
    projection! { fill_notification, change_notification, Notification, NotificationChange, |o, v| {
        expire_timeout / ExpireTimeout => publish(o, notification::EXPIRE_TIMEOUT, v);
        app_name / AppName => publish(o, notification::APP_NAME, v);
        app_icon / AppIcon => publish(o, notification::APP_ICON, v);
        summary / Summary => publish(o, notification::SUMMARY, v);
        body / Body => publish(o, notification::BODY, v);
        urgency / Urgency => publish(o, notification::URGENCY, v as i32);
        actions / Actions => actions(o, v);
        has_action_icons / HasActionIcons => publish(o, notification::HAS_ACTION_ICONS, v);
        resident / Resident => publish(o, notification::RESIDENT, v);
        transient / Transient => publish(o, notification::TRANSIENT, v);
        desktop_entry / DesktopEntry => publish(o, notification::DESKTOP_ENTRY, v);
        image / Image => image(o, v);
        has_inline_reply / HasInlineReply => publish(o, notification::HAS_INLINE_REPLY, v);
        inline_reply_placeholder / InlineReplyPlaceholder => publish(o, notification::INLINE_REPLY_PLACEHOLDER, v);
        hints / Hints => publish(o, notification::HINTS, crate::variant::variant_map(o, &v));
    }}
    #[test]
    fn tracking() {
        use dux_services::notifications::{Action, CloseReason, Notification, NotificationChange, NotificationEvent};
        let o = crate::tests::qml(
            r#"import Quickshell.Services.Notifications
        NotificationServer {
            actionsSupported: true
            onNotification: n => { n.tracked = n.urgency === NotificationUrgency.Normal }
            property var first: trackedNotifications.values[0]
            property string label: first ? first.summary + first.actions[0].text : ""
        }"#,
        );
        let n = Notification {
            actions: vec![Action { identifier: "quit".into(), text: "Quit".into() }],
            ..Default::default()
        };
        receive(&o, NotificationEvent::Notification { id: 7, notification: Box::new(n), last_generation: false });
        receive(&o, NotificationEvent::Changed(7, NotificationChange::Summary("Confirm ".into())));
        assert_eq!(o.get_named("label").unwrap().text().as_ref(), "Confirm Quit");
        let first = o.get_named("first").unwrap().as_object().unwrap();
        let action = || values(&first, &first.get(notification::ACTIONS))[0].as_object().unwrap();
        let original = action();
        receive(
            &o,
            NotificationEvent::Changed(
                7,
                NotificationChange::Actions(vec![Action { identifier: "quit".into(), text: "Exit".into() }]),
            ),
        );
        assert_eq!(o.get_named("label").unwrap().text().as_ref(), "Confirm Exit");
        assert!(original == action());
        receive(&o, NotificationEvent::Closed(7, CloseReason::Dismissed));
        assert!(o.get_named("label").unwrap().text().is_empty());
    }
    #[test]
    fn retaining() {
        use dux_services::notifications::{CloseReason, Notification, NotificationEvent};
        let o = crate::tests::qml(
            r#"import Quickshell.Services.Notifications
        NotificationServer {
            id: server
            property string told
            onNotification: n => { n.tracked = true; wrapper.createObject(server, { notice: n }) }
            property Component made: Component {
                id: wrapper
                QtObject {
                    id: self
                    required property Notification notice
                    property Connections c: Connections {
                        target: self.notice?.Retainable ?? null
                        function onDropped() { told += "dropped " + target.retained + " " }
                        function onAboutToDestroy() { told += "gone "; self.destroy() }
                    }
                    Component.onDestruction: told += "wrapper "
                }
            }
            property RetainableLock lock: RetainableLock {
                object: server.trackedNotifications.values[0] ?? null
                onRetainedChanged: told += "retained " + retained + " "
            }
        }"#,
        );
        let e = o.engine().clone();
        let told = || {
            e.poll();
            let slot = o.ty().slot(dux_engine::Atom::new("told")).unwrap();
            let told = o.get(slot).text().to_string();
            o.set(slot, "");
            told
        };
        let arrive = |id| {
            let notification = Box::new(Notification::default());
            receive(&o, NotificationEvent::Notification { id, notification, last_generation: false });
            rows(&o, notification_server::TRACKED_NOTIFICATIONS)[0].downgrade()
        };
        let n = arrive(1);
        receive(&o, NotificationEvent::Closed(1, CloseReason::Expired));
        assert_eq!(told(), "dropped false gone wrapper ");
        assert!(n.upgrade().is_none());

        let lock = o.get_named("lock").unwrap().as_object().unwrap();
        let slot = |name| lock.ty().slot(dux_engine::Atom::new(name)).unwrap();
        let n = arrive(2);
        // Without the binding, which lets go when the notification leaves the model.
        lock.assign(slot("object"), n.upgrade().unwrap().into()).unwrap();
        lock.set(slot("locked"), true);
        receive(&o, NotificationEvent::Closed(2, CloseReason::Expired));
        assert_eq!(told(), "dropped false retained true ");
        assert!(n.upgrade().is_some());
        lock.set(slot("locked"), false);
        assert_eq!(told(), "gone wrapper ");
        assert!(n.upgrade().is_none());
        assert!(!lock.flag(slot("retained")));
    }
}

#[cfg(target_os = "linux")]
struct Owner(WeakObj);
#[cfg(target_os = "linux")]
pub(crate) fn handover(new: &Engine, old: &Engine) {
    if new.provided::<Owner>().is_some_and(|o| o.0.upgrade().is_some())
        && let Some(server) = old.provided::<dux_services::notifications::NotificationServer>()
    {
        new.provide(server);
    }
}
