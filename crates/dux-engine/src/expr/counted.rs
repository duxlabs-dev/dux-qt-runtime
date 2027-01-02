//! Link a counted loop to numeric registers for this call. No QML or JS can run between the
//! guard and the last store. In particular an observed destination takes the VM path from the start.
//! Reads and writes still run in order: two ids can name the same object and writes may round.

use std::rc::Rc;

use dux_qml::unit::Op;

use crate::context::{Found, Scope};
use crate::{Atom, Member, Obj, Slot, Value};

type Reg = usize;
enum Operand {
    Object(Obj),
    Number(Reg),
}

enum Step {
    Read(Obj, Slot, Reg),
    Write(Obj, Slot, Reg),
    Binary(Op, Reg, Reg, Reg),
    Neg(Reg, Reg),
}

#[derive(Default)]
struct Program {
    registers: Vec<f64>,
    steps: Vec<Step>,
    stack: Vec<Operand>,
}

impl Program {
    fn push(&mut self, initial: f64) -> Reg {
        let r = self.registers.len();
        self.registers.push(initial);
        self.stack.push(Operand::Number(r));
        r
    }

    fn number(&mut self) -> Option<Reg> {
        match self.stack.pop()? {
            Operand::Number(r) => Some(r),
            _ => None,
        }
    }

    fn property(&mut self, name: Atom) -> Option<(Obj, Slot)> {
        let Operand::Object(o) = self.stack.pop()? else { return None };
        let Member::Prop(slot) = o.member(name)? else { return None };
        Some((o, slot))
    }

    fn read(&mut self, o: Obj, slot: Slot) -> Option<()> {
        o.untracked_number(slot)?;
        let r = self.push(0.);
        self.steps.push(Step::Read(o, slot, r));
        Some(())
    }

    fn write(&mut self, o: Obj, slot: Slot, r: Reg) -> Option<()> {
        if !o.silent_number(slot) {
            return None;
        }
        self.steps.push(Step::Write(o, slot, r));
        self.stack.push(Operand::Number(r));
        Some(())
    }

    fn link(&mut self, scope: &Rc<Scope>, func: u32, ops: &[Op], locals: usize) -> Option<()> {
        let doc = scope.ctx.doc();
        let find = |i| {
            let name = doc.function(func).first + i;
            // Never instantiate a singleton or import a script while checking a later instruction.
            if doc.free_atom(name).str().starts_with(char::is_uppercase) {
                return None;
            }
            if scope.ctx.id_named(doc.free_atom(name)).is_none()
                && scope.obj.upgrade()?.member(doc.free_atom(name)).is_none()
            {
                return None;
            }
            Some(scope.find(name))
        };
        for op in ops {
            match *op {
                Op::Local(i) if (i as usize) < locals => self.stack.push(Operand::Number(i as usize)),
                Op::Number(n) => {
                    self.push(n);
                }
                Op::Load(i) => match find(i)? {
                    Found::Id { out: 0, index } => self.stack.push(Operand::Object(scope.ctx.id(index)?)),
                    Found::Scope(Member::Prop(slot)) => self.read(scope.obj.upgrade()?, slot)?,
                    _ => return None,
                },
                Op::Get(i) => {
                    let (o, slot) = self.property(doc.string(i))?;
                    self.read(o, slot)?;
                }
                Op::Set(i) => {
                    let r = self.number()?;
                    let (o, slot) = self.property(doc.string(i))?;
                    self.write(o, slot, r)?;
                }
                Op::SetFree(i) => {
                    let Found::Scope(Member::Prop(slot)) = find(i)? else { return None };
                    let r = self.number()?;
                    self.write(scope.obj.upgrade()?, slot, r)?;
                }
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem => {
                    let (b, a) = (self.number()?, self.number()?);
                    let dst = self.push(0.);
                    self.steps.push(Step::Binary(*op, a, b, dst));
                }
                Op::Neg => {
                    let a = self.number()?;
                    let dst = self.push(0.);
                    self.steps.push(Step::Neg(a, dst));
                }
                Op::Pop => {
                    self.stack.pop()?;
                }
                _ => return None,
            }
        }
        Some(())
    }
}

// There is deliberately no fallback from here. The only mutation possible is a number replacing
// another number in an already present slot. No subscription, type or object can change.
fn execute(steps: &[Step], r: &mut [f64]) {
    for step in steps {
        match *step {
            Step::Read(ref o, slot, dst) => r[dst] = o.untracked_number(slot).expect("guarded number"),
            Step::Write(ref o, slot, src) => assert!(o.assign_unheard(slot, Value::Number(r[src])).is_ok()),
            Step::Neg(a, dst) => r[dst] = -r[a],
            Step::Binary(op, a, b, dst) => {
                r[dst] = match op {
                    Op::Add => r[a] + r[b],
                    Op::Sub => r[a] - r[b],
                    Op::Mul => r[a] * r[b],
                    Op::Div => r[a] / r[b],
                    Op::Rem => r[a] % r[b],
                    _ => unreachable!(),
                }
            }
        }
    }
}

pub(super) fn run(
    scope: &Rc<Scope>,
    func: u32,
    ops: dux_qml::unit::Ops,
    args: &[Value],
    bound: u32,
    end: u32,
) -> Option<Value> {
    let Value::Number(n) = *args.get(bound as usize)? else { return None };
    // Leave very long loops to the VM's execution limits.
    if !(0.0..=10_000_000.).contains(&n) || scope.engine().ok()?.capturing() {
        return None;
    }
    let counter = scope.function(func).params as usize;
    let mut program = Program::default();
    for arg in args.get(..counter)? {
        let Value::Number(n) = *arg else { return None };
        program.registers.push(n);
    }
    program.registers.push(0.);
    let ops: Vec<Op> = ops.iter().collect();
    let (body, tail) = ops.split_at_checked(end as usize)?;
    program.link(scope, func, body.get(1..)?, counter + 1)?;
    if !program.stack.is_empty() {
        return None;
    }
    let split = program.steps.len();
    let result = match tail {
        [Op::Undefined, Op::Return] => None,
        [ops @ .., Op::Return] => {
            program.link(scope, func, ops, counter)?;
            Some(program.number()?)
        }
        _ => return None,
    };
    let (body, tail) = program.steps.split_at(split);
    let r = &mut program.registers;
    for i in 0..n.ceil() as u32 {
        r[counter] = f64::from(i);
        execute(body, r);
    }
    execute(tail, r);
    Some(result.map_or(Value::Undefined, |i| Value::Number(r[i])))
}
