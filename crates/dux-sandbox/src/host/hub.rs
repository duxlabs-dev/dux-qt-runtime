//! The thread that looks after all workers, and how others reach it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::outbox::Outbox;
use super::session::{Parts, Session};
use super::{Event, Order, Taken, Wake};
use crate::reactor::{Listener, Owner, Reactor, Teller};
use crate::window::{Input, WindowOrder};

/// Orders nobody has done yet, which is never more than a few.
const MAX_ORDERS: usize = 16 << 10;
pub const TOO_MUCH: &str = "the sandbox doesn't keep up with the shell";

/// What other threads have to say to this one.
struct Door {
    /// There is a thread, which looks for new workers before it ends.
    open: bool,
    /// From when it has started.
    teller: Option<Teller>,
    new: Vec<(Arc<Link>, Parts)>,
    /// Workers that there are orders for, or that can go on.
    told: BTreeSet<u32>,
    last: u32,
}

static DOOR: Mutex<Door> =
    Mutex::new(Door { open: false, teller: None, new: Vec::new(), told: BTreeSet::new(), last: 0 });

impl Door {
    fn close(&mut self) {
        (self.open, self.teller) = (false, None);
        self.told.clear();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn tell(worker: u32) {
    let mut door = lock(&DOOR);
    door.told.insert(worker);
    if let Some(teller) = &door.teller {
        teller.tell();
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

impl Orders {
    fn add(&mut self, order: Order) {
        // Of these only the last counts.
        match (self.list.back_mut(), &order) {
            (Some(Order::Presented { surface, commit }), Order::Presented { surface: same, commit: newer })
                if surface == same =>
            {
                *commit = *newer;
                return;
            }
            (
                Some(Order::Window(WindowOrder::Input { surface, input: input @ Input::PointerMove(..) })),
                Order::Window(WindowOrder::Input { surface: same, input: newer @ Input::PointerMove(..) }),
            ) if surface == same => {
                *input = newer.clone();
                return;
            }
            _ => {}
        }
        if self.list.len() < MAX_ORDERS {
            self.list.push_back(order);
        } else {
            self.over = true;
        }
    }
}

impl Link {
    pub fn order(&self, order: Order) {
        let mut orders = lock(&self.orders);
        let first = orders.list.is_empty();
        orders.add(order);
        drop(orders);
        if first {
            tell(self.number);
        }
    }

    /// The next order, if there is one.
    pub fn next(&self) -> Option<Order> {
        lock(&self.orders).list.pop_front()
    }

    pub fn is_over(&self) -> bool {
        lock(&self.orders).over
    }

    /// Gives its orders another turn, if there are any left.
    pub fn go_on(&self) {
        if !lock(&self.orders).list.is_empty() {
            tell(self.number);
        }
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
        teller.tell();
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
    let mut waiting = Vec::new();
    let result =
        result.and_then(|(mut reactor, listener)| look_after(&mut reactor, &listener, &mut sessions, &mut waiting));
    // Without a way to wait for anything there can be no workers.
    let Err(error) = result else { return };
    let mut door = lock(&DOOR);
    door.close();
    waiting.append(&mut door.new);
    drop(door);
    let error = format!("the sandbox stopped working: {error}");
    waiting.iter().for_each(|(link, _)| link.fail(error.clone()));
    // No worker waits for the one before it to be over.
    sessions.values_mut().for_each(|session| session.end(-1, error.clone()));
}

/// Until there is nothing left to look after.
fn look_after(
    reactor: &mut Reactor,
    listener: &Listener,
    sessions: &mut BTreeMap<u32, Session>,
    waiting: &mut Vec<(Arc<Link>, Parts)>,
) -> std::io::Result<()> {
    loop {
        let mut door = lock(&DOOR);
        waiting.append(&mut door.new);
        if waiting.is_empty() && sessions.is_empty() {
            door.close();
            return Ok(());
        }
        let told = std::mem::take(&mut door.told);
        drop(door);
        // First, as one that is to end can be in the way of a new one.
        for number in told {
            turn(sessions, number, Session::orders);
        }
        let is_held_up = |parts: &Parts| sessions.values().any(|session| session.is_in_the_way_of(parts));
        let can_go = |(link, parts): &mut (Arc<Link>, Parts)| link.is_over() || !is_held_up(parts);
        for (link, parts) in waiting.extract_if(.., can_go).collect::<Vec<_>>() {
            let number = link.number;
            if link.is_over() {
                // Heard only if the shell still has it, and has asked too much of it meanwhile.
                link.fail(TOO_MUCH.into());
                continue;
            }
            match catch_unwind(AssertUnwindSafe(|| Session::start(reactor, link.clone(), parts))) {
                Ok(Ok(session)) => {
                    sessions.insert(number, session);
                    // It may have been told of some already.
                    turn(sessions, number, Session::orders);
                }
                Ok(Err(error)) => link.fail(error),
                Err(_) => link.fail("an error in the sandbox".into()),
            }
        }
        if sessions.is_empty() {
            continue;
        }
        let happened = reactor.wait()?;
        if happened.key == listener.key() {
            // Before the lists are emptied, so that what is added from here on wakes this thread again.
            listener.heard();
            continue;
        }
        turn(sessions, happened.owner.worker, |session| {
            session.happened(happened.owner.part, happened.key, happened.what);
        });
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
