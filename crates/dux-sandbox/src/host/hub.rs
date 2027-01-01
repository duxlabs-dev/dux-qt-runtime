//! The thread that looks after all workers, and how others reach it.

use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::outbox::Outbox;
use super::session::{Parts, Session};
use super::{Event, Order, Taken, Wake};
use crate::reactor::{Listener, Owner, Reactor, Teller, What};

/// What other threads have to say to this one, by the number of the worker. 0 is for one that is new.
#[derive(Default)]
struct Door {
    /// There is a thread, which looks for new workers before it ends.
    open: bool,
    /// From when it has started.
    teller: Option<Teller>,
    new: Vec<(Arc<Link>, Parts)>,
    last: u32,
}

static DOOR: Mutex<Door> = Mutex::new(Door { open: false, teller: None, new: Vec::new(), last: 0 });

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn tell(worker: u32) {
    if let Some(teller) = &lock(&DOOR).teller {
        teller.tell(worker.into());
    }
}

/// What a worker's two sides in the shell have in common.
pub struct Link {
    pub number: u32,
    orders: Mutex<Orders>,
    outbox: Mutex<Outbox>,
    wake: Wake,
}

#[derive(Default)]
struct Orders {
    list: VecDeque<Order>,
    /// Nobody gives any more, and the worker is to end.
    over: bool,
}

impl Link {
    pub fn order(&self, order: Order) {
        let mut orders = lock(&self.orders);
        orders.list.push_back(order);
        let first = orders.list.len() == 1;
        drop(orders);
        if first {
            tell(self.number);
        }
    }

    /// The orders since the last time, and whether there are no more to come.
    pub fn orders(&self) -> (VecDeque<Order>, bool) {
        let mut orders = lock(&self.orders);
        (std::mem::take(&mut orders.list), orders.over)
    }

    pub fn push(&self, event: Event, bytes: usize) {
        let (wakes, replaced) = lock(&self.outbox).push(event, bytes);
        drop(replaced);
        if wakes {
            (self.wake)();
        }
    }

    pub fn is_full(&self) -> bool {
        lock(&self.outbox).is_full()
    }

    pub fn take(&self) -> Taken {
        let (taken, goes_on) = lock(&self.outbox).take();
        if goes_on {
            tell(self.number);
        }
        if taken.more {
            (self.wake)();
        }
        taken
    }

    pub fn let_go(&self) {
        let left = lock(&self.outbox).close();
        drop(left);
        let mut orders = lock(&self.orders);
        orders.over = true;
        orders.list.clear();
        drop(orders);
        tell(self.number);
    }

    fn fail(&self, error: String) {
        self.push(Event::Ended { code: -1, error }, 0);
    }
}

pub fn add(parts: Parts, wake: Wake) -> Result<Arc<Link>, String> {
    let mut door = lock(&DOOR);
    if !door.open {
        std::thread::Builder::new()
            .name("sandbox".into())
            .spawn(run)
            .map_err(|error| format!("could not start a thread for the sandbox: {error}"))?;
        door.open = true;
    }
    door.last += 1;
    let link = Arc::new(Link { number: door.last, orders: Mutex::default(), outbox: Mutex::default(), wake });
    door.new.push((link.clone(), parts));
    if let Some(teller) = &door.teller {
        teller.tell(0);
    }
    Ok(link)
}

fn run() {
    let mut sessions = BTreeMap::new();
    let result = Reactor::new().map(|reactor| {
        let listener = reactor.scope(Owner { worker: 0, part: 0 }).listen();
        lock(&DOOR).teller = Some(listener.teller());
        (reactor, listener)
    });
    let result = result.and_then(|(mut reactor, listener)| look_after(&mut reactor, &listener, &mut sessions));
    // Without a way to wait for anything there can be no workers.
    let Err(error) = result else { return };
    let mut door = lock(&DOOR);
    (door.open, door.teller) = (false, None);
    let new = std::mem::take(&mut door.new);
    drop(door);
    let error = format!("the sandbox stopped working: {error}");
    new.iter().for_each(|(link, _)| link.fail(error.clone()));
    for mut session in sessions.into_values() {
        session.end(-1, error.clone());
    }
}

/// Until there is nothing left to look after.
fn look_after(
    reactor: &mut Reactor,
    listener: &Listener,
    sessions: &mut BTreeMap<u32, Session>,
) -> std::io::Result<()> {
    loop {
        let mut door = lock(&DOOR);
        let new = std::mem::take(&mut door.new);
        if new.is_empty() && sessions.is_empty() {
            (door.open, door.teller) = (false, None);
            return Ok(());
        }
        drop(door);
        for (link, parts) in new {
            let number = link.number;
            match catch_unwind(AssertUnwindSafe(|| Session::start(reactor, link.clone(), parts))) {
                Ok(Ok(session)) => {
                    sessions.insert(number, session);
                    // What was said before this thread could be told of it.
                    turn(sessions, number, |session| session.orders());
                }
                Ok(Err(error)) => link.fail(error),
                Err(_) => link.fail("an error in the sandbox".into()),
            }
        }
        if sessions.is_empty() {
            continue;
        }
        let happened = reactor.wait()?;
        if happened.key != listener.key() {
            turn(sessions, happened.owner.worker, |session| {
                session.happened(happened.owner.part, happened.key, happened.what);
            });
        } else if let What::Told(number) = happened.what {
            turn(sessions, u32::try_from(number).unwrap_or(0), |session| session.orders());
        }
    }
}

/// One worker's. What goes wrong in it is the end of that one and no other.
fn turn(sessions: &mut BTreeMap<u32, Session>, number: u32, run: impl FnOnce(&mut Session)) {
    let Some(session) = sessions.get_mut(&number) else { return };
    let result = catch_unwind(AssertUnwindSafe(|| {
        run(session);
        session.settle()
    }));
    let gone = result.unwrap_or_else(|_| {
        catch_unwind(AssertUnwindSafe(|| {
            session.end(-1, "an error in the sandbox".into());
            session.settle()
        }))
        .unwrap_or(true)
    });
    if gone {
        sessions.remove(&number);
    }
}
