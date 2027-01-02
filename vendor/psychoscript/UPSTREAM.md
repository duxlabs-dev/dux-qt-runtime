# Upstream

A modified copy of [anomalyco/psychoscript](https://github.com/anomalyco/psychoscript), `rust/crates/psychoscript`,
at `bca03a8c46e9bd1bd741f105be14d3f07ee90fe3`. MIT, see [LICENSE](LICENSE). The recorded conformance cases
under `tests/cases` are left out.

Changes in this copy are listed here.

## Host records

- `HostCtx::same_record` compares primitive fields in shared data shapes. `for_each_own_string` also visits hidden keys in the same pass, including array length. `record_fields` visits plain data fields without invoking accessors.
- `HostCtx::watch_writes` counts writes to objects through the collector's barrier, for a host that keeps an index of records while script may run.

## Strings

- String.fromCodePoint accepts surrogate code points, including unpaired ones.
- In a live session `+`, templates and `concat` make texts of up to 128 MiB (`MAX_JOINED_LEN`), as the host hands over
  longer ones than a program may make. `concat` had no limit, and has that of 16 MiB elsewhere. `replace` and
  `replaceAll` of a text have none.
- The collector counts the bytes of the texts longer than 16 MiB that these make (`Vm::gc_long_text`), not only their
  slots. A cycle starts after 64 MiB of them in a call that may collect, and after 4 MiB between two entries, or more
  if the last cycle left many.
- Joining a text that ends in half a character takes the joined text's slot out of the table only if no collection counts on
  it (`Strings::last_is_new`). Upstream, one that is under way then looks past the end ("Internal interpreter error").

## Local dates

- In live sessions, resolve skipped and repeated local times using the offsets observed in Qt 6.12.1.
- Share the text parser’s transition rule with QML date literals and locale parsing through `qml_text_utc`.
- Legacy date strings without a clock use midnight UTC in QML.

## Array order

- In live QML sessions, Array.sort with a comparator follows the comparison and partition order observed on Qt 6.12.1.
- A host's list of values (`HostClass::spreads`) is sorted stably there, as Qt sorts its sequences.

## Relocation

- Assign inline cache slots as the decoder reads each property instruction.

- Deflate source text in shipped function sets and expand it on demand for traces and function text.

- Let a host give a mapped function set its installed source URL without rewriting the bytecode.

## Live host objects

- Count owned strings of at least 64 KiB towards an idle collection after 4 MiB. A clipboard read may occupy just one slot.

- Exposed the data-only path of `HostCtx::get` as `get_data` so a binding can decline a read
  before any getter, proxy or host hook runs. `HostCtx::truthy` tests heap primitives too.
- Added `HostCtx::array_item` for a present array element without looking up inherited getters.
- Added `HostCtx::find_data` for strict equality on fields of records in a short, dense array.
  It refuses before a getter, a hole or a replacement for `Array.prototype.find` can run.
- `Look::date_field` reads a field of a host timestamp using the VM's date getters and clock.
  `Look::same_date_field` checks the original getter once for two plain dates. Calendar getters
  skip the time within the day and time getters skip the calendar conversion.
  `Look::same_calendar_day` checks all three original getters before comparing local day numbers.
- `HostCtx::push_data` appends to an array that only has its items while `push` is the original one.
- `HostCtx::original_string_method` checks a builtin on `String.prototype` without invoking a getter
  before handling a string method itself.
- Added `HostCtx::object_literal` for a new object whose fields are defined without calling
  setters on the prototype.
- `HostCtx::literal_template` keeps an unexposed, empty record alive while its
  shape is in use. `instantiate_literal` copies the slots into a fresh object.
  `array_from` builds a dense array directly in its final storage.
- `absent_host_field` checks the wrapper and its prototypes for a name the host
  class does not declare, without going through an accessor.
- `numeric_date` constructs a Date after checking its constructor. The host can
  check a Date formatter and the ordinary record writes used by a default locale
  before omitting that temporary.

- Added `HostClass`, `HostClassId`, `PropKey` and the `HostCtx` registration and wrapper APIs.
  Classes live in the thread-local store of a `LiveSession`. Their hooks can use single-threaded
  state. Release any Rust borrows before calling back into JS.
- Added a VM object kind for direct named and indexed reads and writes, membership, deletion,
  enumeration, JSON, coercion and calls. Named methods are shared on the class prototype.
  Expose that prototype as a callable object's `prototype` to support class-specific `instanceof`.
  String atoms exposed to a class stay rooted until session drop, so caches can use
  `PropKey::atom()` within one session. Keep caches separate across sessions.
- Weakly interned wrappers by class and full-width handle. The collector removes dead entries
  and runs finalizers after sweep bookkeeping. Session teardown finalizes remaining wrappers.
  Live objects cannot be snapshotted. The registry contributes to allocated byte estimates.
- Added `tests/host_object.rs` and a release loop benchmark. Run
  `cargo run -p psychoscript --release --no-default-features --features compiler --example host_object`.
  The full upstream suite also needs the omitted fixtures. From the workspace root, link
  `conformance`, `bench` and `vendor/psychoscript/tests/cases` to `rust/conformance`, `rust/bench`
  and `rust/crates/psychoscript/tests/cases` respectively in a checkout of the revision above.

- In a live session a function's text is `function name() { [native code] }`, and two errors read as Qt's do: of a
  value that is not iterable, and of an invalid date's ISO text.

## Debug compiler stack

- Raised the debug-only compile stack estimate from 16 to 32 KiB per nesting unit.
  On Linux aarch64 the upstream hostile-input test overflowed the helper thread stack
  compiling 1,000 chained calls. Release sizing and the syntax nesting limit are unchanged.

## Indexed function sets and QML scopes

- Added `compile_functions(file, source, specs, resolver)`. Each `FunctionSpec` spans the original
  file in UTF-8 bytes (exclusive end). `FunctionSpec::expression(name, span)` defaults to sloppy,
  synchronous and parameterless. Set `params` to the text between parentheses and `body` to
  `FunctionBody::Statements` for a statement list. `FunctionBody::Function` takes a complete function
  or arrow expression with its own signature. Generated wrappers are compile-time syntax only.
  Source positions are translated back to the original file before serialization.
- Translate compressed source offsets in place. Move each function and its nested closures into
  the encoder in order, so their bytecode needs no second copy.
- `FunctionSpec::edits` replaces ranges within a function's span before it is compiled, for QML's
  type annotations, `as` and completion values. Positions stay the original file's.
- Added `compile_script(file, source, edits, sloppy, (watched, replaced), resolver)`. Its edits keep the length of what
  they replace. Call index 0 to initialize the script and
  obtain a namespace of live top-level bindings. The resolver receives the function index (0 for a
  script) and a free name, returning `Resolution::{Global, HostSlot(u32), Reject}`.
- Added `CompiledFunctions::{to_bytes, from_bytes}` with a format of its own ("PSFS"): each function
  is a program with only the constants, names and strings it uses. `from_bytes` checks all of them.
  `from_shared_bytes` copies nothing and checks only the frame. A session decodes a function, checked
  as well, when it is first called, so unused functions take no memory. Positions and names for errors (`Sites`) stay encoded until one is raised. The bytecode has instructions for scope reads, writes, typeof and global writes.
  Unit IDs are patched into scope instructions at load. Closures inherit their parent's u64 scope.
- Inside `LiveSession::enter`, use `ctx.set_scope_host(host)?` once and
  `let set = ctx.load_functions(&compiled, unit)?;` per unit. Use
  `ctx.call_function(&set, index, scope, this, args)` or
  `ctx.function_value(&set, index, scope)`. All four APIs are fallible. The three `ScopeHost`
  methods take context, u32 unit, u64 scope and u32 slot in that order. The setter also takes a Val.
  `scope_type_of` returns a representative Val, defaulting to undefined on lookup error.
  `scope_get` is also told whether the name itself is called (`f(1)`, `f?.(1)`, `(f)(1)`, not with spread arguments), as
  only then a function of Qt's comes with its `this`.
- Added `ctx.error_info(error)`, integration tests and the `functions` benchmark example.

## Live entry and QML value types

- Cached the last scope's callable per loaded function index. The cache starts empty and shares
  pins across clones of a LoadedSet. Dropping the set releases these pins. Live sessions default
  to the representation ceiling for object and string counts, retaining explicit limits.
- Added `ctx.pin(value) -> Option<Pinned>`. Clone the pin to share ownership and use
  `ctx.get_root(pin.root())` to read it. The last drop queues an O(1) release for the next entry
  or GC. Manual Root handles and explicit unroot still work.
- Use `let owner = live.shared(); let handle = owner.handle();` before entering. The weak
  `SessionHandle` can be cloned into callbacks. Enter with `handle.with(|ctx| ...)`.
  In a hook use `ctx.with_reentry(|| native_dispatch())` when native_dispatch might call
  handle.with. This lends the VM through scoped-tls-hkt for that dynamic extent and prevents
  outstanding Rust views into the VM across the call. Re-entry without a loan returns an error.
  Same-thread stack extension uses corosensei on Linux and macOS, aarch64 and x86_64. Other targets
  retain the original stack budget. Native recursion is bounded and throws RangeError.
  `src/native_stack.rs` notes which stack a thread is on and what is left of it, for the VM and, through
  `with_stack`, for native code that calls itself without a call into JavaScript in between. Built-ins and hooks nest
  1024 deep in a live session, 512 elsewhere.
- Added HostClass::equals, to_primitive and parent. Parent::Array supports indexed iteration,
  forEach, map, filter, some, every and find variants. Map keys retain wrapper identity.
  See tests/entry.rs and the release example functions.

## Script language and built-ins

- Script compilation respects strict directives and per-entry sloppy mode. Added globalThis,
  implicit global assignments and runtime global-object configuration. Sloppy simple parameters
  share cells with mapped arguments. Strict and non-simple parameter lists keep separate values.
  For-in checks membership again before yielding a key.
- Added plain and bound function construction, lazy function prototypes, new.target,
  Symbol.hasInstance, ordinary function and object coercion, primitive boxing and derived
  constructors. With the compiler feature the Function constructor and indirect eval compile
  dynamically in global scope. Eval called by its name is direct in what `compile_functions` and
  `compile_script` compile and in code compiled dynamically, see below, and indirect in other programs.
- `new.target` lives in the first local after the parameters. Only constructing writes it, and only for a function that
  reads it (`ProtoMeta::new_target`). Arrows read it through a cell of the function around them.
- A template string converts its values as `+` does, as in Qt 6.12.1: `valueOf` before `toString`, and a symbol throws.
- Added unique and registered symbols, well-known keys, symbol-aware enumeration, JSON filtering
  and collector tracing, also of a symbol that only a closure's cell holds. Private class elements use hidden lexical
  keys with brand checks.
  A function keyed by a symbol is named `[x]` after the symbol's text, and has no name where that is empty, as in Qt.
  Static blocks run in field initialization order. Added object literal prototype syntax,
  legacy getter and setter methods, prototype mutation and indexed property descriptors.
- Added generic Array operations for array-like objects, including arguments and host lists.
  Callback iteration reads the receiver while iterating. Several mutators copy to an array and
  write back, so their observable read/write order can differ on proxies and accessors.
  `toString` calls the receiver's own `join`. `concat` takes the items of a list and of an array's proxy, and any other
  receiver as one item.
  Typed arrays have a shared constructor and prototype. Its `from` and `of` make the kind that the receiver is or
  extends, and throw for any other.
- Writing the element after an array's last calls the setter a prototype has for that index (`Vm::write_elem`).
- An object can't get a property or an element that a frozen prototype holds by writing to it.
- Added Proxy and Proxy.revocable, Reflect methods and trap dispatch for property operations,
  calls and construction. Added WeakRef and FinalizationRegistry for object targets with
  collector processing and queued cleanup callbacks. Strict code throws for a `delete` that a
  trap refuses. A frozen host object keeps its properties without a throw. Runtime snapshots refuse proxies, weak
  references, registries, mapped arguments and dynamic symbols. Compiled code can create them
  after loading.
- A class that extends a proxy is the `new.target` of its trap, `Reflect.construct` of a proxy has the proxy itself as
  the default, and `Array.isArray` looks at a proxy's target.
- Moved arguments creation out of the dispatch loop and reduced temporaries in the recursive
  host copy to preserve the debug stack margin at value depth 200 on a 512 KiB thread.
- Added tests/language.rs and updated the affected upstream expectations for language changes.
  The test262 example runs external fixtures in a subprocess. See [TEST262.md](TEST262.md)
  for the result, coverage limits and remaining failures.

## Handler scope lifetime

- Added `ctx.call_function_tracked(&set, index, scope, this, args)` returning
  `(Result<Val, Val>, bool)`. A false flag means this call did not retain its scope. If the
  scope is unique to this call the host can release it immediately, even on an exception.
  The tracker records executed closure creation, self bindings and sloppy arguments that
  expose the callee. Async and generator entries always report true. Temporary closures may
  also produce true. This is a conservative lifetime hint, independent of collector timing.
  The functions example measures both.

## Platform safety

- Audited the crate including tests and the buffer built-ins. Replaced Linux and Android
  thread clock FFI and Linux test affinity calls with safe nix APIs. On Apple, initialize
  the Mach thread info structure directly. On Windows, use OwnedHandle for shared ownership,
  closing and thread safety. The only exceptions to deny(unsafe_code) are in thread_clock.rs
  for the Apple Mach and Windows kernel APIs. Each remaining FFI operation documents its
  handle lifetime, ABI or output storage requirements.

## Qt sequence, error, date and event-loop behavior

- QML list enumeration, membership and copying follow the recorded list_reflection case.

- Parent::Array wrappers stay distinct from arrays for Array.isArray. Methods inherit from
  Array.prototype. Sequence mutations use indexed writes and truncate through length.
  Splice and unshift buffer displaced values when growing so writes past the end are
  consecutive. Sort collects its input before running the comparator. Reduce, reduceRight
  and flatMap now deliver the original receiver to callbacks. JSON.stringify visits list
  items by index and length. See tests/qml.rs for a mutable sequence host.
- Added non-enumerable Error.prototype getters for lineNumber, columnNumber and fileName.
  Live sessions keep creation sites until sweep, independently of the visible stack text.
- A Date reads the texts Qt 6.12.1 reads and no others: ISO, also with a space for the `T`, and complete dates like
  `Dec 24, 2026` or `12/24/2026 10:30 PM`. JavaScriptCore's wider set took `24 dec` or `2` for a day in 2001. Recorded in
  tests/conformance/js/date_text.
- Live Date display uses the local clock offset at that instant. Recorded with Qt 6.12.1
  QJSEngine on Linux for midnight UTC, 2 January 2020. UTC gave
  `Thu Jan 2 00:00:00 2020 GMT`, New York `Wed Jan 1 19:00:00 2020 GMT-0500`,
  Paris `Thu Jan 2 01:00:00 2020 GMT+0100` and Kathmandu
  `Thu Jan 2 05:45:00 2020 GMT+0545`. In July New York gave GMT-0400.
  ISO serialization and the standalone runtime retain their original formats.
- Live sessions accept cycles. JSON.stringify rejects them with the Qt transcript's
  `TypeError: Cannot convert circular structure to JSON`.
- To interleave promise reactions and host events, call
  `shared.set_auto_drain_jobs(false)?` or `live.set_auto_drain_jobs(false)` before entry.
  After a turn use `has_jobs() -> bool` and post a turn to call `run_job() -> bool` once.
  Check again after that turn. Both session types also expose
  `try_run_job() -> Result<bool, Diagnostic>` to surface a fatal or busy error. Poll the
  shared session between entries. Auto-draining remains enabled by default.

## Direct eval in compiled handlers

- With the compiler feature, direct calls to the original eval can read and write
  the caller's lexical cells and use the handler's resolved host slots. Closures
  created by eval retain the same cells, unit and scope. Indirect calls still run
  against globals. New eval instructions and binding metadata change the bytecode
  schema. Recompile stored function sets.
- Slot names must occur in the statically compiled handler. Names appearing only
  in a dynamic string have no entry in the compile-time resolver. Declarations
  inside eval stay local to that evaluation even in sloppy code. Calls via
  spread and shadowed identifiers use normal function dispatch.

## Host type names

- Added HostClass::has_instance for QML type objects. An explicit JS
  Symbol.hasInstance takes precedence. Returning Some supplies the test or
  a thrown value even for a non-callable host. None retains ordinary instanceof.

## Qt failure messages

- Matched live session reads, writes, missing methods, non-callable values,
  invalid constructors and missing globals to Qt 6.12.1 on Linux. Verified with
  tests/conformance/record.py --one using the probes in tests/qml.rs. Plain writes
  to nullish bases use "Value is undefined and could not be converted to an object"
  (or null). Compound writes first fail as reads. Static method errors include
  the key and converted receiver. Dynamic calls identify the callee value.
  Standalone programs retain the upstream messages.
- `JSON.parse` of invalid text fails with "JSON.parse: Parse error" in live sessions, whatever is wrong with it.
- `x += …` as a statement reads `x` first when the right side writes it. Upstream reads it after that. Reported as
  https://github.com/anomalyco/psychoscript/issues/570; drop this once it is fixed there.
- What was thrown last (`Vm::thrown`) is forgotten once the collector frees it. Upstream, a later error in the same place
  of the heap passes for it and names its line. Reported as https://github.com/anomalyco/psychoscript/issues/569; drop
  this once it is fixed there.

## Scripts that wait for a host call

- Added `ctx.suspend() -> Option<Waiting>` and `ctx.resume(&waiting, outcome)` (`src/suspend.rs`). In a
  `HostClass::call` that a call instruction made, `suspend` parks the script's frames in the heap when that call
  returns, with the machinery host calls use to wait for promises in their arguments. No native frame or stack is
  kept, so nested entries, other waiting scripts and collections in between need nothing special.
- `ctx.call_detached` and `ctx.call_function_tracked` enter functions whose result the host doesn't need: those and
  async functions can wait. Anywhere else `suspend` returns `None` and the host call has to return.
- Dropping a `Waiting` lets go of its frames at the next entry. `ctx.forget_waiting()` lets go of all.
- See `tests/suspend.rs`.

## Checks

- Under Miri the stack counts as unused and is never switched: its locals have unrelated addresses. The depth limits
  still hold.
- The tests that read recordings left out here need the feature `upstream-fixtures`, so that the others build without.
- The feature `test-clock`, which only this crate's own tests turn on, adds a clock that moves with the program's work
  (`src/time.rs`). Five tests of `tests/clock.rs` that failed on a busy machine use it, in `tests/fake_clock.rs`.
- Setting a prototype checks the time limit while it walks the chain, and `console.table` for each row. Both ran for
  seconds past it.
- Walks up a prototype chain take their length off the budget between two looks at the clock (`Vm::climb`), and every
  eighth built-in or BigInt operator looks whether the last ones were slow (`Vm::long_step`). A loop over either ran
  far past its time limit.
- A regular expression ends at the time limit too: a search that takes many steps asks the clock now and then, which
  needs a change to regress (`vendor/regress`). The matcher for simple patterns hands over when it repeats itself.

## Document method calls

- A callable host object may resolve a bytecode call to a closure and receiver with
  `HostClass::call_target`. The interpreter pushes a frame in the current run. A host method
  still needs its return value, so it blocks suspension of an outer detached entry.
  `HostCtx::cached_function` exposes the same scoped closure used by `call_function`.
- A `CallTarget` can have `Types`. The interpreter checks plain arguments and results against them itself and has
  `HostClass::convert` see to the others. The frame is a `FrameKind::Typed`, which holds the host object.

## Call sites

- `SessionHandle::running_scope` and `find_running_scope` give the scope of the functions in progress, so that a host needs
  no list of its own of whose code runs.
- `HostCtx::site(skip)` gives the source and offset of a program frame, for hosts that compare call sites.

## Speed

- `src/vm/hot.rs` is a short loop in front of `run_frames` that keeps the frame's part of the stack as a slice. It
  takes the instructions whose operands are what they mostly are and leaves everything else, unchanged, to
  `run_frames`. The step budget and the fuel count the same in both. A new instruction needs nothing there.
- The short loop calls plain closures and returns from them itself (`call_plain`, `return_plain`). The stack may then be
  longer than the operands; what lies beyond them is readable and means nothing.
- A called closure first runs without a frame (`run_light`): as far as its instructions can't throw, call nothing and
  make nothing. It gets its frame at the first other one. Functions that can't end without one (`may_end_light`) get it
  at once, others after 100 calls on end that needed theirs.
- It also calls a function that a name of a scope of the host stands for, once the host said that the answer holds
  (`scope_values`). `method_known` finds a method on the object, its prototype or the one above without a search.
- `write_known` writes a property of a record where the last one was, and `GetPropW` reads there what `o.x++` is about to
  write. `a[i] = v` whose value nobody uses compiles to `SetElemDrop`.
- A callback of `map`, `filter`, `sort`, `reduce` and their like that returns is called again in the same frame, Qt's
  order of `sort` included (`qml_sort::next_within`).
- `for (...; i < 10; i++)` keeps its constant limit in a local, so that it ends in `ForLoopLt` as one with a variable does.
  `x++` whose value nobody uses doesn't keep what `x` was.
- Conditions of `if`, `while`, `for` and `?:` jump from within `&&`, `||` and `!` (`test`) and make no value of them.
  `a[k] = v` converts no key ahead where `k` is a primitive and `v` can do nothing.
- `Vm::fast_native` answers `Math`, string searches, `Date.prototype.getTime` and a few more without a native call. The
  functions are tagged (`FastMath`), so a program that replaces one gets its own.
- `Object.assign` and spread copy the shape and the values of a record whole when no key can meet a setter
  (`clone_shaped`, `assigns_data`).
- `Strings::keys` remembers the atoms of the last strings that were looked up as keys. The collector takes a string out
  when it frees it.
- The code units of a long text beyond ASCII are made once reads by position have walked as far as that takes, and kept
  until the turn of the event loop is over (`src/wide.rs`), so a loop over one doesn't walk it again for every character.
  `indexOf` and its like look in the UTF-8 where both texts have one, and a search with a regular expression no longer
  copies its text.
- Reading and writing an entry of a `Map`, `Set` or `WeakMap` is answered by `Vm::fast_native` too. A string key's atom is
  remembered (`Strings::lookup_id`).
- `HostCtx::keep_scope_values` lets a host say that what it answered for a name of a scope holds until other host code
  runs.
  `HostCtx::keep_scope_objects` says the same of a write, after which only the objects that were read still count, and
  `HostCtx::keep_written` that the written value is what a read would give.
- `HostCtx::keep_always` does so for a member of a host object, a name of a scope, a callable that has no `call_target`
  and an object that `HostClass::convert` gave back as it was, until the host calls `Lasting::end` or a collection begins.
  `HostCtx::keep_names` lets it say that a write or a call changed nothing that it answered for names of scopes.
- That a host object has none of a name is kept in the same way, and the short loop then finds the method of its class.
- The short loop reads and writes properties of host objects itself, and reads them by index. It also enters and leaves
  functions with types whose arguments fit as they are (`takes_as_is`), calls methods of a host class
  (`call_class_method`) and writes names of a scope (`write_scope_top`).
- `HostCtx::repin` has a pin hold another value, for a host that stores one script object after the other.
- `for (const x of list)` over a list of the host makes no result objects, as with an array.
- `Val` holds its value packed in a word, so that it is passed in registers.
- Patterns of characters and classes in a row are matched in ASCII text by `src/builtins/regexp_simple.rs`. `replace`
  hands its callback the arguments without an array for each match, and pieces of one character are the shared
  strings. These don't count against `max_strings`, so two cases of `tests/engine_caps.rs` use two characters.
- A chain of `+` that has a string literal is compiled to its operands and one `Concat`. The new instruction
  `ToAddend` converts an operand where the addition would have.
- `ClockProvider::utc_offset` gives the offset without the zone's name, which cost three strings for each `setHours`.
- `HostCtx::collect_in_next_call` lets a call the host makes collect garbage in its loops, as a program's own run does.
  Upstream, a call from a `LiveSession` keeps everything it makes until it returns. Only the session's own entry can
  allow it, for the values of an entry around it have no roots.
- Short strings go on in another buffer after 64 KB (`next_arena`) instead of in one that doubles.
- A long text doesn't go on in the short strings' buffer (`Strings::extends`), from which a collection copies each text
  that shares its start there. Reported as https://github.com/anomalyco/psychoscript/issues/568; drop this once it is
  fixed there.
- `HostCtx::instantiate_literal` gives a field the string that the `LiteralTemplate` had there last if the text is the
  same.
- What the host lets go of (`Releases`) waits in the thread's `LiveStore`, not behind a mutex: a pin cannot leave its
  thread. `HostCtx::pin` takes back 32 at a time, so a long call uses few root slots.
- `Pinned::same_object` and `is_host_object` answer without the VM: nothing else gets an object's number while a pin
  holds it. `object_id` numbers each object it is asked about, which costs a table entry until the object is swept.
- In a `LiveSession` a program reads an error's `stack` as Qt writes it: `name@file:line`, without a header.
- An array method asks a list of the host (`HostClass::edit`) before its first write, so one that only changes at its
  end refuses `splice` and its like with nothing done, and one that takes only some values leaves the others out.
- `HostCtx::keep_while` keeps an object as long as another is reachable, as the entry of a `WeakMap` does, or for good.
  The collector goes through all that the host keeps so (`KeptSlots`) after the tables, without a table for each.
- `HostClass::has_own` tells a host that a program put something on one of its objects itself, or has it as the key of a
  `WeakMap` or `WeakSet`: with the object, which is only held weakly, that would go too. A callable object of the host
  takes names the host doesn't have, as any function does. What a program put on an object is listed after the host's
  names, can be deleted, and is written where it is a value that can be.
- `HostClass::tag` names a host object for `Object.prototype.toString`, and `HostClass::spreads` has `[].concat` take the
  items of one.
- In a live session a sort without a comparator orders everything by its string, numbers and objects too, and
  `encodeURI` and its like, `RegExp`, `exec` and `test` convert what they get as JavaScript does, with the methods of
  the program or the host. So do the numbers that `slice` and its like take. `JSON.parse` parses the text of an object,
  `Object.assign` and `Array.from` take primitives, `repeat(NaN)` is empty, and `toUTCString` and `toGMTString` write a
  date as Qt does.
- In a live session `JSON.stringify` of an error gives what a program put on it alone, as JavaScript does, and the
  string `inf` is an infinite number, as Qt has it. There `"".indexOf("")` is -1, and `split` gives an empty string for
  a group that took no part.
- Expose `shortest_digits`, `to_int32` and `js_pow` for QML expressions.
- `Math.random` starts from a hash with a random key, not from the time as it is: that gave programs started within a
  second nearly the same first number.
- A host that will be still can ask for one more cycle (`LiveSession::want_gc`), which can also be the first that
  `LiveSession::defer_first_gc` put off, have long tables give back most of the room they have left
  (`LiveSession::tighten`), and let go of the code of functions that weren't called lately (`HostCtx::forget_calls`,
  `HostCtx::release_functions`). The next call decodes it again into the same places. The next collection looks through
  that code for its names, and through no other (`Gc::code_came_back`).
- `SourceText::read` inflates the text of a packed function set for whoever reads it. In a session it stays until the
  host's call ends (`LiveRoots::texts`), as an error reads it for each line of its `stack`.
- `tests/hot_loop.rs` compares all this with Qt 6.12.1.
