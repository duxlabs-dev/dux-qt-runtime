//! Direct eval links dynamic bytecode to the lexical cells visible at the call
//! site. Keep the bindings on closures, never on the shared global object.
use crate::{value::Value, vm::Vm};

impl Vm {
    #[cfg(not(feature = "compiler"))]
    pub(crate) fn direct_eval(&mut self, _fi: usize, argc: usize) -> Result<bool, Value> {
        self.call_op(argc)
    }

    #[cfg(feature = "compiler")]
    pub(crate) fn direct_eval(&mut self, fi: usize, argc: usize) -> Result<bool, Value> {
        use crate::{
            bytecode::{Capture, Op},
            value::Slot,
        };
        use rustc_hash::FxHashMap;
        use std::sync::Arc;

        let at = self.stack.len() - argc - 2;
        let intrinsic = self.stack[at]
            .obj()
            .is_some_and(|id| Some(id) == self.realm.eval);
        if !intrinsic || argc == 0 {
            return self.call_op(argc);
        }
        let Value::Str(s) = self.stack[at + 2].get() else {
            return self.call_op(argc);
        };
        let mut source = self.text(s).to_owned();
        self.stack.truncate(at);
        let f = &self.frames[fi];
        let (base, pc, code) = (f.base, f.pc, f.func.code.clone());
        let unit = match code[pc - 1] {
            Op::StrictEval(_, unit) => {
                source.insert_str(0, "\"use strict\";\n");
                unit
            }
            Op::DirectEval(_, unit) => unit,
            _ => unreachable!(),
        };
        let mut cells = Vec::new();
        let mut bindings = FxHashMap::default();
        for &op in code[..pc - 1].iter().rev() {
            let (cell, name) = match op {
                Op::EvalCell(i, a) | Op::EvalConstCell(i, a) => {
                    (self.stack[base + i as usize].0 as u32, a)
                }
                Op::EvalOuter(i, a) | Op::EvalConstOuter(i, a) => (f.upvals[i as usize], a),
                _ => break,
            };
            if (cell as usize) >= self.cells.len() {
                return Err(self.tdz_error(name));
            }
            let readonly = matches!(op, Op::EvalConstCell(..) | Op::EvalConstOuter(..));
            bindings.insert(name, (cells.len() as u32, readonly));
            cells.push(cell);
        }
        let mut hosts = FxHashMap::default();
        for op in code.iter().rev().skip(1) {
            let &Op::EvalHost(slot, a) = op else { break };
            hosts.insert(a, slot);
        }
        let scope = self.closure_scope(base);
        let this = self.stack[base - 1].get();
        let module = crate::run::compile_dynamic(&source, self.stack_remaining())
            .map_err(|e| self.syntax_error(&e.message))?;
        let entry = self.load_unit(&module, unit)?;

        // Existing capture indexes must stay stable. Forward the extra cells
        // through each intermediate function, even if only a child uses them.
        let protos = &mut self.protos[entry..];
        let mut parent_counts = vec![0; protos.len()];
        for p in protos.iter() {
            for &op in p.code.iter() {
                if let Op::Closure(child) = op {
                    parent_counts[child as usize - entry] = p.meta.captures.len() as u32;
                }
            }
        }
        for (i, p) in protos.iter_mut().enumerate() {
            let p = Arc::make_mut(p);
            let count = p.meta.captures.len() as u32;
            if i != 0 && !cells.is_empty() {
                let meta = Arc::make_mut(&mut p.meta);
                let mut captures = meta.captures.to_vec();
                captures
                    .extend((0..cells.len() as u32).map(|j| Capture::Upval(parent_counts[i] + j)));
                meta.captures = captures.into_boxed_slice();
            }
            let called = crate::functions::take_called(Arc::make_mut(&mut p.meta));
            for (pc, op) in Arc::make_mut(&mut p.code).iter_mut().enumerate() {
                let (Op::GetGlobal(g)
                | Op::StoreGlobal(g)
                | Op::StoreSloppy(g)
                | Op::TypeofGlobal(g)) = *op
                else {
                    continue;
                };
                let name = self.global_names[g as usize];
                if let Some(&(j, readonly)) = bindings.get(&name) {
                    *op = match *op {
                        Op::GetGlobal(_) => Op::GetUpvalChk(count + j, name),
                        Op::TypeofGlobal(_) => Op::TypeofUpval(count + j, name),
                        _ if readonly => Op::ThrowConst(name),
                        _ => Op::SetUpval(count + j),
                    };
                } else if let Some(&slot) = hosts.get(&name) {
                    *op = match *op {
                        Op::GetGlobal(_) if called.contains(&(pc as u32)) => {
                            Op::ScopeGet(slot | crate::functions::CALLED_BIT, unit)
                        }
                        Op::GetGlobal(_) => Op::ScopeGet(slot, unit),
                        Op::TypeofGlobal(_) => Op::ScopeTypeof(slot, unit),
                        _ => Op::ScopeSet(slot, unit),
                    };
                }
            }
        }
        if protos.len() > 1 {
            self.retain_scope(base);
        }
        let id = self.alloc_function(
            self.protos[entry].clone(),
            cells.into(),
            Slot::UNDEF,
            Slot::UNDEF,
            scope,
        );
        if id == u32::MAX {
            return Err(Value::Undef);
        }
        self.push(Value::Obj(id));
        self.push(this);
        self.call_op(0)
    }
}
