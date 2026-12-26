// Ported from src/services/greetd of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register("Quickshell.Services.Greetd", &[], &[("GreetdState", &GREETD_STATE), ("Greetd", &GREETD)]);
}

class! {
    GREETD_STATE "GreetdState", mod greetd_state {
        qt: "GreetdState";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Inactive",
                1 => "Authenticating",
                2 => "Ready to Launch",
                3 => "Launching",
                4 => "Launched",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Inactive = 0,
                Authenticating = 1,
                ReadyToLaunch = 2,
                Launching = 3,
                Launched = 4,
            }
        }
    }
}

class! {
    GREETD "Greetd", mod manager {
        qt: "Greetd";
        kind: Kind::Singleton;
        state: |_| Rc::new(Root::default());
        props {
            AVAILABLE "available": Ty::Bool, flag::READONLY;
            STATE "state": Ty::Enum("Enum"), flag::READONLY;
            USER "user": Ty::String, flag::READONLY;
        }
        signals {
            AUTH_MESSAGE "authMessage"("message", "error", "responseRequired", "echoResponse");
            AUTH_FAILURE "authFailure"("message");
            READY_TO_LAUNCH "readyToLaunch";
            LAUNCHED "launched";
            ERROR "error"("error");
        }
        methods {
            "createSession" => |o, a| command!(o, a, api::Greetd, |s| {
                s.create_session(&arg(a, 0).text());
            });
            "cancelSession" => |o, a| command!(o, a, api::Greetd, |s| {
                s.cancel_session();
            });
            "respond" => |o, a| command!(o, a, api::Greetd, |s| {
                s.respond(&arg(a, 0).text());
            });
            "launch" => launch;
        }
    }
}
#[cfg(target_os = "linux")]
use dux_services::greetd as api;

#[derive(Default)]
struct Root {
    #[cfg(target_os = "linux")]
    quit: Cell<bool>,
}
impl Native for Root {
    #[cfg(target_os = "linux")]
    fn begin(&self, o: &Obj) {
        let (env, log) = environment(o);
        listen!(o, api::Greetd, Rc::new(api::Greetd::start(&env, &log, o.engine().waker())), event);
    }
}
fn launch(o: &Obj, a: &[Value]) -> ResultValue {
    command!(o, a, api::Greetd, |s| {
        let strings = |n| values(o, &arg(a, n)).iter().map(Value::to_string).collect::<Vec<_>>();
        o.state::<Root>().unwrap().quit.set(a.get(2).is_none_or(Value::truthy));
        s.launch(&strings(0), &strings(1));
    })
}
#[cfg(target_os = "linux")]
fn event(o: &Obj, event: api::GreetdEvent) {
    use api::{GreetdChange::*, GreetdEvent::*};
    use manager::*;
    match event {
        Changed(Available(x)) => o.set(AVAILABLE, x),
        Changed(State(x)) => o.set(STATE, x as i32),
        Changed(User(x)) => o.set(USER, x),
        AuthMessage { message, error, response_required, echo_response } => {
            o.emit(AUTH_MESSAGE, &[message.into(), error.into(), response_required.into(), echo_response.into()])
        }
        AuthFailure(message) => o.emit(AUTH_FAILURE, &[message.into()]),
        Error(message) => o.emit(ERROR, &[message.into()]),
        ReadyToLaunch => o.emit(READY_TO_LAUNCH, &[]),
        Launched => {
            o.emit(LAUNCHED, &[]);
            let e = o.engine();
            if o.state::<Root>().unwrap().quit.get()
                && let Ok(qt) = e.singleton(&e.native_type(&dux_engine::builtin::QT))
            {
                e.invoke(&qt, "quit", &[]);
            }
        }
    }
}
