// Ported from src/services/pam of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.Services.Pam",
        &[],
        &[("PamResult", &PAM_RESULT), ("PamError", &PAM_ERROR), ("PamContext", &PAM_CONTEXT)],
    );
}

class! {
    PAM_RESULT "PamResult", mod pam_result {
        qt: "PamResult";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Success",
                1 => "Failed",
                2 => "Error occurred while authenticating",
                3 => "The authentication method has no more attempts available",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Success = 0,
                Failed = 1,
                Error = 2,
                MaxTries = 3,
            }
        }
    }
}

class! {
    PAM_ERROR "PamError", mod pam_error {
        qt: "PamError";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                1 => "Failed to start the PAM session",
                2 => "Failed to try authenticating",
                3 => "Internal error occurred",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                StartFailed = 1,
                TryAuthFailed = 2,
                InternalError = 3,
            }
        }
    }
}

class! {
    PAM_CONTEXT "PamContext", mod pam_context {
        qt: "PamContext";
        state: |_| Rc::new(Context::default());
        props {
            ACTIVE "active": Ty::Bool;
            CONFIG "config": Ty::String => Def::Str("login");
            CONFIG_DIRECTORY "configDirectory": Ty::String => Def::Str("/etc/pam.d");
            USER "user": Ty::String;
            MESSAGE "message": Ty::String, flag::READONLY;
            MESSAGE_IS_ERROR "messageIsError": Ty::Bool, flag::READONLY;
            RESPONSE_REQUIRED "responseRequired": Ty::Bool, flag::READONLY;
            RESPONSE_VISIBLE "responseVisible": Ty::Bool, flag::READONLY;
        }
        signals {
            COMPLETED "completed"("result");
            ERROR "error"("error");
            PAM_MESSAGE "pamMessage";
        }
        methods {
            "start" => pam_context_start;
            "abort" => abort;
            "respond" => respond;
        }
    }
}
#[cfg(target_os = "linux")]
use dux_services::pam as api;
use pam_context::*;

#[derive(Default)]
struct Context {
    requested: Cell<bool>,
    #[cfg(target_os = "linux")]
    conversation: RefCell<Option<Rc<api::PamConversation>>>,
}
impl Native for Context {
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        match slot {
            ACTIVE => {
                if v.truthy() {
                    self.start(o)
                } else {
                    self.abort(o)
                }
                None
            }
            CONFIG | CONFIG_DIRECTORY | USER if o.flag(ACTIVE) => {
                o.warn("Cannot change PamContext configuration while it is active.");
                None
            }
            CONFIG_DIRECTORY if let Some(ctx) = o.ctx() => {
                let url = dux_engine::link::resolve_url(ctx.doc().url(), &v.text());
                Some(Value::str(dux_quick::file_of(&url).map_or(url, |path| path.to_string_lossy().into_owned())))
            }
            _ => Some(v),
        }
    }
    fn complete(&self, o: &Obj) {
        if self.requested.get() {
            self.start(o)
        }
    }
    fn leaving(&self, _: &Obj) {
        #[cfg(target_os = "linux")]
        self.conversation.take();
    }
}
impl Context {
    fn start(&self, o: &Obj) {
        self.requested.set(true);
        if !o.is_complete() || o.flag(ACTIVE) {
            return;
        }
        #[cfg(target_os = "linux")]
        {
            let config = api::PamConfig {
                directory: o.string(CONFIG_DIRECTORY).as_ref().into(),
                config: o.string(CONFIG).to_string(),
                user: o.string(USER).to_string(),
            };
            let (_, log) = environment(o);
            let e = o.engine();
            let helper = e.provided_or(api::PamHelper::default);
            if let Some(c) = api::PamConversation::start(&log, &config, &helper, e.waker()) {
                self.conversation.replace(Some(Rc::new(c)));
                e.provided_or(Conversations::default).0.borrow_mut().insert(o.id(), o.downgrade());
                e.on_poll(poll);
                publish(o, ACTIVE, true);
                return;
            }
        }
        self.requested.set(false);
    }
    fn abort(&self, o: &Obj) {
        self.requested.set(false);
        if !o.flag(ACTIVE) {
            return;
        }
        #[cfg(target_os = "linux")]
        self.conversation.take();
        publish(o, ACTIVE, false);
        o.set(MESSAGE, "");
        o.set(MESSAGE_IS_ERROR, false);
        o.set(RESPONSE_REQUIRED, false);
    }
}
fn pam_context_start(o: &Obj, _: &[Value]) -> ResultValue {
    o.state::<Context>().unwrap().start(o);
    Ok(o.flag(ACTIVE).into())
}
fn abort(o: &Obj, _: &[Value]) -> ResultValue {
    o.state::<Context>().unwrap().abort(o);
    Ok(Value::Undefined)
}
fn respond(o: &Obj, a: &[Value]) -> ResultValue {
    #[cfg(target_os = "linux")]
    if let Some(c) = o.state::<Context>().unwrap().conversation.borrow().as_ref() {
        c.respond(&arg(a, 0).text());
    }
    let _ = (o, a);
    Ok(Value::Undefined)
}
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Conversations(RefCell<std::collections::HashMap<u64, WeakObj>>);
#[cfg(target_os = "linux")]
fn poll(e: &Engine) {
    let all = e.provided_or(Conversations::default);
    all.0.borrow_mut().retain(|_, weak| {
        let Some(o) = weak.upgrade() else { return false };
        let Some(c) = o.state::<Context>().unwrap().conversation.borrow().clone() else { return false };
        for event in c.drain() {
            let weak = weak.clone();
            let current = Rc::downgrade(&c);
            e.later(move || {
                if let Some(o) = weak.upgrade()
                    && current.upgrade().is_some()
                {
                    receive(&o, event)
                }
            });
        }
        true
    });
}
#[cfg(target_os = "linux")]
fn receive(o: &Obj, event: api::PamEvent) {
    use api::PamEvent::*;
    match event {
        Message { message, is_error, response_required, response_visible } => {
            o.set(MESSAGE, message);
            o.set(MESSAGE_IS_ERROR, is_error);
            o.set(RESPONSE_VISIBLE, response_visible);
            o.set(RESPONSE_REQUIRED, response_required);
            o.emit(PAM_MESSAGE, &[]);
        }
        Error(reason) => {
            o.state::<Context>().unwrap().abort(o);
            o.emit(ERROR, &[(reason as i32).into()]);
            o.emit(COMPLETED, &[(api::PamResult::Error as i32).into()]);
        }
        Completed(result) => {
            o.state::<Context>().unwrap().abort(o);
            o.emit(COMPLETED, &[(result as i32).into()]);
        }
    }
}
