// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub fn register(e: &Engine) {
    e.register(
        "Quickshell.Services.Polkit",
        &[],
        &[("PolkitAgent", &AGENT), ("AuthFlow", &FLOW), ("Identity", &IDENTITY)],
    )
}
class! {
    AGENT "PolkitAgent", mod agent {
        qt: "qs::service::polkit::PolkitAgent";
        state: |_| Rc::new(Agent::default());
        props {
            PATH "path": Ty::String;
            REGISTERED "isRegistered": Ty::Bool, flag::READONLY;
            ACTIVE "isActive": Ty::Bool, flag::READONLY;
            FLOW "flow": Ty::Object("AuthFlow"), flag::READONLY;
        }
        signals {
            START "authenticationRequestStarted";
        }
    }
}
class! {
    IDENTITY "Identity", mod identity {
        kind: Kind::Abstract("use AuthFlow.identities");
        props {
            ID "id": Ty::Int, flag::READONLY;
            NAME "string": Ty::String, flag::READONLY;
            DISPLAY "displayName": Ty::String, flag::READONLY;
            GROUP "isGroup": Ty::Bool, flag::READONLY;
        }
    }
}
class! {
    pub(crate) FLOW "AuthFlow", mod flow {
        qt: "qs::service::polkit::AuthFlow";
        kind: Kind::Abstract("use PolkitAgent.flow");
        state: |_| Rc::new(Flow::default());
        props {
            MESSAGE "message": Ty::String, flag::READONLY;
            ICON "iconName": Ty::String, flag::READONLY;
            ACTION "actionId": Ty::String, flag::READONLY;
            COOKIE "cookie": Ty::String, flag::READONLY;
            ALL "identities": Ty::Array, flag::READONLY;
            SELECTED "selectedIdentity": Ty::Object("Identity");
            REQUIRED "isResponseRequired": Ty::Bool, flag::READONLY;
            PROMPT "inputPrompt": Ty::String, flag::READONLY;
            VISIBLE "responseVisible": Ty::Bool, flag::READONLY;
            SUPPLEMENT "supplementaryMessage": Ty::String, flag::READONLY;
            ERROR "supplementaryIsError": Ty::Bool, flag::READONLY;
            COMPLETED "isCompleted": Ty::Bool, flag::READONLY;
            SUCCESS "isSuccessful": Ty::Bool, flag::READONLY;
            CANCELLED "isCancelled": Ty::Bool, flag::READONLY;
            FAILED "failed": Ty::Bool, flag::READONLY;
        }
        signals {
            ACCEPT "authenticationSucceeded";
            FAIL "authenticationFailed";
            CANCEL "authenticationRequestCancelled";
        }
        methods {
            "submit" => |o, a| respond(o, Some(arg(a, 0)));
            "cancelAuthenticationRequest" => |o, _| respond(o, None);
        }
    }
}

#[derive(Default)]
struct Agent {
    #[cfg(target_os = "linux")]
    service: RefCell<Option<Rc<dux_services::polkit::PolkitAgent>>>,
}
impl Native for Agent {
    #[cfg(target_os = "linux")]
    fn destroyed(&self, _: &Obj) {
        self.service.take();
    }
    fn complete(&self, o: &Obj) {
        if o.string(agent::PATH).is_empty() {
            o.set(agent::PATH, "/org/quickshell/PolkitAgent")
        }
        #[cfg(target_os = "linux")]
        if config(o).platform.is_some() {
            reload::after(o, linux::start)
        }
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s == agent::PATH && !old.text().is_empty() {
            o.set_quiet(s, old.clone());
            o.warn("cannot change path after it has been set")
        }
    }
}
#[derive(Default)]
struct Flow {
    #[cfg(target_os = "linux")]
    data: RefCell<dux_services::polkit::AuthFlow>,
}
#[cfg(not(target_os = "linux"))]
impl Native for Flow {}
fn respond(o: &Obj, response: Option<Value>) -> Result<Value, Error> {
    #[cfg(target_os = "linux")]
    if let Some(s) = linux::service(o) {
        let cookie = o.string(flow::COOKIE);
        if let Some(value) = response { s.submit(&cookie, &value.text()) } else { s.cancel(&cookie) }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (o, response);
    Ok(Value::Undefined)
}
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use dux_services::polkit::{PolkitAgent, PolkitEvent};
    struct Owner(dux_engine::WeakObj);
    pub(super) fn service(flow: &Obj) -> Option<Rc<PolkitAgent>> {
        flow.parent()?.state::<Agent>()?.service.borrow().clone()
    }
    pub(super) fn start(o: &Obj) {
        let e = o.engine();
        if e.provided::<Owner>().and_then(|owner| owner.0.upgrade()).is_some() {
            o.warn("only one PolkitAgent can be active");
            return;
        }
        e.provide(Rc::new(Owner(o.downgrade())));
        let (env, log) = crate::services::environment(o);
        o.state::<Agent>().unwrap().service.replace(Some(Rc::new(PolkitAgent::start(
            &env,
            &log,
            &o.string(agent::PATH),
            Default::default(),
            e.waker(),
        ))));
        e.on_poll(poll)
    }
    fn poll(e: &Engine) {
        if let Some(owner) = e.provided::<Owner>()
            && let Some(o) = owner.0.upgrade()
            && let Some(s) = o.state::<Agent>().and_then(|a| a.service.borrow().clone())
        {
            for event in s.drain() {
                let weak = owner.0.clone();
                e.later(move || {
                    if let Some(o) = weak.upgrade() {
                        update(&o, event)
                    }
                })
            }
        }
    }
    impl Native for Flow {
        fn changed(&self, o: &Obj, slot: Slot, old: &Value) {
            if slot != flow::SELECTED {
                return;
            }
            let all = values(o, &o.get(flow::ALL));
            let selected = o.get(slot);
            let Some(index) = all.iter().position(|v| v.same(&selected)) else {
                o.set_quiet(slot, old.clone());
                return;
            };
            if index != self.data.borrow().selected_identity
                && let Some(s) = service(o)
            {
                s.select_identity(&o.string(flow::COOKIE), index)
            }
        }
    }
    fn update(o: &Obj, event: PolkitEvent) {
        use PolkitEvent::*;
        let current = o.obj(agent::FLOW);
        match event {
            RegisteredChanged(value) => o.set(agent::REGISTERED, value),
            RequestStarted(req) => {
                let f = services::child(o, &FLOW);
                let all = req
                    .identities
                    .into_iter()
                    .map(|v| {
                        let i = services::child(&f, &IDENTITY);
                        i.set(identity::ID, v.id);
                        i.set(identity::NAME, v.name);
                        i.set(identity::DISPLAY, v.display_name);
                        i.set(identity::GROUP, v.is_group);
                        Value::from(i)
                    })
                    .collect::<Vec<_>>();
                f.set(flow::ALL, all.clone());
                f.set(flow::SELECTED, arg(&all, 0));
                f.set(flow::MESSAGE, req.message);
                f.set(flow::ICON, req.icon_name);
                f.set(flow::ACTION, req.action_id);
                f.set(flow::COOKIE, req.cookie);
                o.set_together(&[(agent::FLOW, f.into()), (agent::ACTIVE, true.into())]);
                o.emit(agent::START, &[])
            }
            FlowChanged(change) => {
                if let Some(f) = current {
                    use flow::*;
                    let state = f.state::<Flow>().unwrap();
                    state.data.borrow_mut().apply(change);
                    let d = state.data.borrow().clone();
                    let all = values(&f, &f.get(ALL));
                    f.set_together(&[
                        (SELECTED, arg(&all, d.selected_identity)),
                        (REQUIRED, d.is_response_required.into()),
                        (PROMPT, d.input_prompt.into()),
                        (VISIBLE, d.response_visible.into()),
                        (SUPPLEMENT, d.supplementary_message.into()),
                        (ERROR, d.supplementary_is_error.into()),
                        (FAILED, d.failed.into()),
                        (CANCELLED, d.is_cancelled.into()),
                        (SUCCESS, d.is_successful.into()),
                        (COMPLETED, d.is_completed.into()),
                    ])
                }
            }
            RequestFinished => {
                o.set_together(&[(agent::FLOW, Value::Null), (agent::ACTIVE, false.into())]);
                if let Some(f) = current {
                    crate::retainable::destroy(&f)
                }
            }
            AuthenticationSucceeded | AuthenticationFailed | RequestCancelled => {
                if let Some(f) = current {
                    let signal = match event {
                        AuthenticationSucceeded => flow::ACCEPT,
                        AuthenticationFailed => flow::FAIL,
                        _ => flow::CANCEL,
                    };
                    f.emit(signal, &[])
                }
            }
        }
    }
    #[test]
    fn a_recreated_agent_can_receive_requests() {
        let first = crate::tests::qml("import Quickshell.Services.Polkit\nPolkitAgent {}");
        let e = first.engine();
        e.provide(Rc::new(ShellConfig {
            env: Env::default().with("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent/private-test-bus"),
            ..Default::default()
        }));
        start(&first);
        first.destroy();
        let second = e.create("file:///tmp/Test.qml").unwrap();
        start(&second);
        assert!(e.provided::<Owner>().unwrap().0.is(&second));
        second.destroy();
        e.shut_down();
    }

    #[test]
    fn lifecycle() {
        use dux_services::polkit::{AuthRequest, Identity, PolkitEvent::*};
        let o = crate::tests::qml(
            r#"import Quickshell.Services.Polkit
        PolkitAgent {
            property string label: isActive ? flow.selectedIdentity.displayName : ""
        }"#,
        );
        assert_eq!(o.string(agent::PATH).as_ref(), dux_services::polkit::DEFAULT_PATH);
        update(
            &o,
            RequestStarted(AuthRequest {
                cookie: String::new(),
                message: String::new(),
                icon_name: String::new(),
                action_id: String::new(),
                identities: vec![Identity { id: 1, name: "test".into(), display_name: "Test".into(), is_group: false }],
            }),
        );
        assert_eq!(o.get_named("label").unwrap().text().as_ref(), "Test");
        update(&o, RequestFinished);
        assert!(o.get_named("label").unwrap().text().is_empty());
    }
}
