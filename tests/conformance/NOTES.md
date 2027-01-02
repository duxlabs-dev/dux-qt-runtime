# Observations from Qt 6.12.1

These describe the recorded examples. They are useful regression targets
even when the order is not specified by the public API.

## Language and signals

- [signal_order](language/signal_order.qml) logs the direct handler first,
  then the two Connections in reverse declaration order, then the listener
  connected in onCompleted.
- [connect_twice](language/connect_twice.qml) delivers twice. One disconnect
  removes both registrations.
- [signal_throw](language/signal_throw.qml) reports a warning, still calls
  the next listener and returns normally to the emitter's try block.
- [id_not_property](language/id_not_property.qml) can resolve a child's id
  lexically even though looking it up on the root yields undefined.

## Types

- [point_reference](types/point_reference.qml) keeps a live reference to
  the property. A local write updates the owner and replacing the owner's
  point changes what the local sees.
- [date_mutation](types/date_mutation.qml) behaves differently. Mutating
  the local Date leaves the owner unchanged. Calling a setter directly
  on the property writes back and emits a change.
- [int_coercion](types/int_coercion.qml) wraps 2147483648 to -2147483648,
  truncates fractions toward zero and assigns zero for nonfinite numbers.
- [undefined_int](types/undefined_int.qml) throws and preserves the previous
  value, while [undefined_var](types/undefined_var.qml) stores undefined.

## Bindings

- [chain](bindings/chain.qml) sees the old downstream values inside the
  source handler. Each dependent handler observes a different intermediate
  state in the same synchronous assignment.
- [diamond](bindings/diamond.qml) publishes 8 and then 10 after the one
  source write. Both branches trigger the sum separately.
- [assign_same](bindings/assign_same.qml) removes a binding even when the
  assigned value equals the current result.
- A `var` that gets the object it already holds says nothing, even when the object changed inside
  ([var_same_object](bindings/var_same_object.qml)). Qt told of every write until 6.8. So a row that `ScriptModel`
  keeps goes on showing what its item said when the row was made, which is what the launcher's highlights do on Qt 6.12
  as well (`launcher_rows_show_the_search_that_made_them` in dux-shell). Differs: the second write of the same `Date`
  is told again there.
- [field_binding](bindings/field_binding.qml) writes one point field and
  detaches the binding for the whole point.

- A function of an item has the item as `this` where its name alone is called (`f(1)`, `(f)(1)`, `f?.(1)`), also in an
  arrow function, and one that a property holds has the item of that property. As a value, for `map`, `call` or `bind`,
  it has none of its own ([binding_this](bindings/binding_this.qml)). Differs: in a method of a `class` a name that is
  called gives no `this` in Qt.
- `x`, `y`, `width`, `height` and `objectName` keep their binding when they are written while being told of what it
  gave: `onXChanged: if (x < 5) x = 5` goes on following. All others lose it, and these as well with any other write
  ([loop_geometry](bindings/loop_geometry.qml)). Differs: with `x = Qt.binding(f)` there Qt keeps the old binding, here
  the new one stays.
- A write to a `list<var>` tells of a change whatever it holds, other lists only when they differ
  ([list_written_again](bindings/list_written_again.qml)).

## JavaScript

- [call_later_identity](js/call_later_identity.qml) replaces the arguments
  and moves the repeated function behind the first arrow. Different arrow
  objects are still separate calls.
- [closure_after_destroy](js/closure_after_destroy.qml) retains a callable
  function, but reading the destroyed object's property by name raises
  ReferenceError.
- What a program puts on an object itself stays as long as the object: `Object.defineProperty`, a symbol, a prototype,
  `Object.freeze`, an entry of a `WeakMap`. By name alone only an object that no document made takes one, and any function
  of a document's, each object's apart ([own_properties](js/own_properties.qml)). Differs: a signal and a native method
  are other functions in Qt each time they are read, here they keep what is put on them, as `Application` by its type's
  name does, and an object that a `WeakMap` leads to by itself alone ends. What has no owner, as an event, has them as long
  as the program has it.
- [keys_qobject](js/keys_qobject.qml) includes notify signals and methods.
  [json_qobject](js/json_qobject.qml) serializes only the data properties.
- [async_syntax](js/async_syntax.qml) reports SyntaxError for an async
  function, while [promise_chain](js/promise_chain.qml) resolves normally.

## What the generated programs found

Found and taken over from Qt:

- Nothing is found in an empty text: `"".indexOf("")` is -1, so a filter that asks for -1 leaves out what has no title.
  `includes` and `search` do find it. A group of `split(/(a)|(,)/)` that took no part gives `""`, `Number("inf")` is
  infinite, and an error as JSON is `{}` ([empty_texts](js/empty_texts.qml)).
- A refused write to a field ends the binding of the property, a refused write to all of it doesn't
  ([binding_lost_in_refused_write](js/binding_lost_in_refused_write.qml)). What fields make of a url, `[]` or an index:
  [value_field_writes](js/value_field_writes.qml).
- A point, size or rectangle next to the one that is there is kept without a signal
  ([tiny_changes](types/tiny_changes.qml)).
- A parameter and a return value of type `date` read no text, a property and a signal do
  ([date_text_argument](types/date_text_argument.qml)).
- A `StackLayout` counts its pages as they come, go and change places, not with the next frame, and hides all but the
  current one again. When one goes it stays with the first page in sight. Out of sight `currentIndex` keeps its number,
  and once a program has set it also in an empty stack; otherwise that has -1. An index set at creation has no signal,
  and a `Repeater` lets go of its pages from the front ([come and go](quick/stack_pages_come_and_go.qml),
  [Repeater](quick/stack_pages_of_a_repeater.qml), [models](quick/stack_models_change.qml),
  [at creation](quick/stack_index_at_creation.qml), [shown by hand](quick/stack_page_shown_by_hand.qml)).
- A `Flow`, `Grid` or `Row` whose `width` becomes `undefined` lays out its items for their own width again
  ([positioner_reset_width](quick/positioner_reset_width.qml)).
- The host of a url is in small letters, also that of `image://Theme/Icon` ([url_host](types/url_host.qml)).
  Two spellings of one url are the same: writing the other gives no signal ([url_spellings](types/url_spellings.qml)).
- Two reads of a `list<Item>` property aren't `==`, unlike those of a `list<int>`
  ([list_identity](language/list_identity.qml)). So a `var` tells of each list it is given, and one bound to `children`
  of each child ([var_of_a_list](bindings/var_of_a_list.qml)). Differs: to `==` they are the same list here, also
  `data` and `visibleChildren`, and two reads in a row count as one until a list changes
  ([lists_read_before](bindings/lists_read_before.qml)).
- A `list<int>` property that goes through functions with types stays the property's own, and `push` changes it there
  ([typed_lists](js/typed_lists.qml)). Differs: a `var` that got one keeps a list of its own in Qt, here an array that
  is made anew at every read, so that `v.push(1)` is lost.
- A typed list's `valueOf()` is its text, and `length` is among its own names
  ([typed_list_itself](js/typed_list_itself.qml)). Differs: a hole
  in an array isn't an element of the list it is converted to.
- What is refused for a required property it lacks, by a view, a `Loader` or an incubator, isn't told of its end
  ([refused_ends_quietly](creation/refused_ends_quietly.qml)). With `createObject()` it was told that it is complete, and
  so is told of both. An incubator doesn't even warn, only its status says so
  ([incubate_refused](creation/incubate_refused.qml)).
- A function isn't taken as a `model`: code is told, and the rows stay
  ([function_as_model](models/function_as_model.qml)). An entry of an array for `ListModel.append()` that is no object
  is a row without values ([append_odd_entries](models/append_odd_entries.qml)). Differs: of one that is an array Qt
  makes roles named `0`, `1` and so on.

Qt's own slips, which work here as JavaScript or the documentation has it. The generator stays away from them, and
`cargo xtask nightly` may still come upon some.

- `"0x10".split(/$/)` has an empty string at its end, and `Array.prototype.toString` joins with its argument.
- Texts Qt counts as never set (`"abc".substr(9)`, `[].join("")`, a `string` nobody wrote) don't begin or end with `""`.
- Positions in a text from 2^32 on start over at 0, and a letter outside the first plane is two for `Array.from`.
- `Object.keys` and what goes through it calls the getters of an object once more.
- The second default of `const [a = 1, b = 2] = []` is wrong when both are missing.
- `new Array(3).slice().sort()` loses its length, a slice of holes has other holes, and a list that changes during
  `for…in` goes on with what it had.
- `return` and `break` in a `try` whose `finally` fails or has a `try` of its own lead elsewhere.
- Arguments are evaluated before Qt finds that the function of an `undefined` isn't there.
- `Object.create(Qt.size(1, 1))`, `Object.is` and `Object.getOwnPropertyNames` of a value, and `valueOf()` of a colour
  give other objects.
- `JSON.stringify` of a whole QML object with a circle in it goes round in another order.
- `sort` of a list of values goes on after its function throws, and doubles entries of a `list<date>`.
- The key in "Cannot read property" is written by its text there, here an object is `[object Object]`.
- `-0` written in the source is 0 in some places.
- In the C locale `localeCompare` gives how far two letters are apart, here too, but only there.
- `times()` of a vector, matrix or colour with a list reads other numbers, and `Number.EPSILON` in a size is lost.
- Numbers beyond 2^53 become other elements of a `list<int>`, and `arg()` writes a whole number that was computed
  with a fraction as a real one.
- `dotProduct` can be off in the last bit of a 32-bit number.
- `darker` and `lighter` of a colour from `Qt.hsla` can be a step off in one channel.
- The spaces around the `family` of a font are cut off.
- `Qt.formatTime` reads the text of a `Date` (`"Thu Jan 1 00:00:00 1970 GMT"`).
- Two template strings within each other don't parse with braces inside.
- Warnings that only Qt has, or has in other words: "Too many arguments, ignoring", "polish() loop",
  "QFont::fromString", "QColor::set…", "Could not convert QVariant(QQuickAnchorLine", the names of list types, and
  the text of an argument that doesn't fit.
- The children of a `Repeater` read `parent` once more when they are destroyed.
- `spacing: -3` next to a single item 3 high makes a `Column` 0 high.
- A page of a `StackLayout` that is a layout gets less room at its first show than its items want that have only a
  `width` and `height`. The items stand in the same places. So does the stack count such pages too small until then.
- An item without an own size in a layout whose `width` or `height` a program has written keeps that in some layouts and
  loses it in others.
- An `implicitWidth` or `implicitHeight` that a program writes to a layout stays here until something in it changes, in
  Qt sometimes less long.
- In uniform cells a span has a place of its own.
- Rows of fixed items in a layout of fractional height can be a pixel off.
- `unshift` on a `list<int>` with something other than an integer literal stores what is in memory there.
- `if (false) continue` in a `finally` leaves out what comes after it.
- Two equal colours of another form (`"red"` and `Qt.hsla(0, 1, 0.5, 1)`) count as a change of the property.
- A string that a parameter, signal argument or return value of type `url` converts is a JavaScript `URL` object
  there, which prints fully encoded and equals no url of a property.
- A layout that isn't visible doesn't read its items again, and an item of it may keep an old size.
- Writing a list to a role of another kind, or anything to a role that holds an item, can crash
  ([role_kinds](models/role_kinds.qml) has the rest).
- The width of cells a span shares with cells that have nothing of their own differs by a few pixels when they
  stretch.
- Of nearly every call that a built-in function refuses Qt says no more than `TypeError: Type error`. Here it says what
  is wrong, and the comparison takes both for the same.
- An error after `?.` is "Cannot call method" in one and "Cannot read property" in the other.
- The functions of `Array.prototype` can be called on a plain number here.
- Destructuring in a `finally` ends the function there, and the place of an error is `<Unknown File>` when a `finally`
  has a `try` of its own.
- `Promise.race()` throws at once, and a class can't extend `null`.
- Colours with channels outside 0 to 1 keep them, and an equal colour of another form tells again.
- Differs: `slice` from beyond the end of an array gives memory that was never set in Qt, a method that isn't there
  behind a `?.` gives `undefined`, and an error has its `fileName` and `lineNumber` as properties of its own.
- An error thrown in a `finally` that a `break` led to is lost there.
- Differs: a `real` property keeps its value and the script throws when `toString()` of what it gets returns an object.
- Differs: a text joined by `+`, a template or `concat` ends at 128 MiB with a RangeError. Qt allows longer ones.
- Differs: a font's `pixelSize` can be infinite in a `var` here, and one near the largest int loses its last digits.
- Differs: a colour that was never set, or is made from what is none, is black here too, but there `valid` is false and
  its hues 0 instead of -1.
- A date before the year 1 prints another year, and `toPrecision`, `cbrt` and `acosh` differ in the last digit.

## Creation

- [complete_tree](creation/complete_tree.qml) completes the root first,
  then sibling branches in reverse order. [destruction_tree](creation/destruction_tree.qml)
  tears down the leaves in declaration order before their parent.
- [required_missing](creation/required_missing.qml) runs onCompleted even
  though createObject returns null and puts the component in Error.
  [required_retry](creation/required_retry.qml) successfully reuses it.
- [repeater_order](creation/repeater_order.qml) completes each delegate
  before itemAdded, and creates all three before root completion.
- [singleton_order](creation/singleton_order.qml) initializes the singleton
  at the first binding read and destroys it after the root.
- An object is the root of an instance of each document its type builds on, and
  of the component that made it. A view's row tells its innermost document of
  the end first and then the component, a Loader the component as a whole,
  `destroy()` the documents from the second innermost outwards
  ([destruction_levels](creation/destruction_levels.qml)).
- What code made inside the object isn't told until its owner is deleted, and
  finds no visual parent then. What its handlers make ends the same way, without
  a bound ([destruction_made](creation/destruction_made.qml)).
- A part that is destroyed alone doesn't run its `Component.onDestruction`, only
  that of instances in it ([destruction_alone](creation/destruction_alone.qml)).
- A ListView or GridView takes a row out before its handlers run, unless the
  view gets another model. PathView, Repeater, Instantiator and Loader don't
  ([row_end_when](quick/row_end_when.qml)).
- While its handlers run a row still follows the model, but no other row's
  removal ([row_end_bindings](quick/row_end_bindings.qml)). What they kept of it
  is gone at the next turn ([row_end_kept](quick/row_end_kept.qml)).
- Differs: when such a handler removes a row the view shows, Qt ends and makes
  the rows in sight again if the view's current row is among them, and otherwise
  places them a row further up, with an `originY` below 0. Here they stay.
- `destroy()` throws on what a view, a Loader or the engine made, also during
  `Component.onCompleted` of what `createObject()` makes
  ([destroy_refused](creation/destroy_refused.qml)).

## Components

- [dynamic_scope](components/dynamic_scope.qml) finds the outer component
  root's property, skipping the intermediate item's property. The Loader
  in [loader_component_context](components/loader_component_context.qml)
  supplies its own context object and the result is different.
- [script_shared](components/script_shared.qml) increments one counter
  across both instances with .pragma library. The ordinary script in
  [script_per_instance](components/script_per_instance.qml) has two counters.
- [inline_enum_instance](components/inline_enum_instance.qml) gets undefined
  when reading the inline enum via the component name. The separate file
  type in [enum_file](components/enum_file.qml) exposes its enum values.

## Models

- [required_roles](models/required_roles.qml) gets the required title but
  no implicit index, model, modelData or other role. [required_model](models/required_model.qml)
  explicitly requests the missing context.
- [repeater_single_role](models/repeater_single_role.qml) supplies the role
  as modelData. [repeater_roles](models/repeater_roles.qml) sees undefined
  for modelData with two named roles.
- [repeater_move](models/repeater_move.qml) and [instantiator_move](models/instantiator_move.qml)
  update all three indexes without remove/add callbacks.
- [required_missing](models/required_missing.qml) reports a count of one
  even though itemAt(0) is null.

- [proxy_changes](models/proxy_changes.qml) and the other `proxy_` cases show
  what a SortFilterProxyModel does. Qt 6.12.1 crashes on `rowCount()` of one
  without a source, on `model = null`, on `function filter(x)` without types
  and on a proxy declared on another one: these work here and have no case.
  Five things differ on purpose. A source that comes after the proxy was
  made is sorted at once, not at the next change of a sorter. New `filters`
  are applied together and before `filtersChanged`, not one by one after it.
  A role that a ListModel gets later is found. What a handler asks of a proxy
  in the middle of a change waits until the change is through: `rowCount()`
  read right after changing the filter there is the one from before, where Qt
  has the new one at once but can keep rows that don't fit or have no source
  row. A proxy that gets its source from a handler of that source's
  `rowsInserted` tells `modelReset` once more.
- Kept different from Qt on purpose, without cases: a ListElement also takes
  `(3)`, `+3` and `("p")`; `incubateObject` warns of a missing required property; a worker script
  can use `.import`.
- Setting a date's part on a property that is bound ends the binding here, and
  a DelegateModel doesn't keep rows that the model removed while they were in
  a persisted group.
- A function of an item that a loader or view let go of can still be called in
  the same turn. Qt says "Internal error" and that it is not a function.
- A WebSocketServer goes on listening when its port or host changes. Qt 6.12.1
  sets `listen` to false one turn later, also when the system chose the port
  (`port: 0`), so [web_socket_port](creation/web_socket_port.qml) ends before that.
- A WebSocket that is made inactive while it still connects is Closed at once. Qt has it in Error for a moment,
  with "Invalid socket descriptor".
- An array that is set as a model is compared with the content that the last one had when it was set, also when it is the
  same array. Views, a Repeater and an Instantiator keep their delegates when that is equal: numbers equal the texts they
  print as, a NaN or a function nothing, and an object inside itself is an empty one. A `DelegateModel` always starts over
  ([array_changed_inside](models/array_changed_inside.qml), [set_equal_values](models/set_equal_values.qml),
  [array_with_cycles](models/array_with_cycles.qml)).
- Delegates that are made later, as while scrolling, see an object of the array as it is then. Qt shows them the copy it
  made when the model was set.

## Quick geometry

- Scripts can add to the end of `children`, `data` and `resources` and cut them there
  ([children_written](quick/children_written.qml)). Outside of strict code Qt loses `children[i] = item` without a
  word, and here with a warning. The index after the last one adds the item.
- The `data` of `Window.window` in a shell window can only be read here. In Qt scripts can add to it and cut it, and with it
  the window's own content.
- `Array.prototype.push.call(item.children, other)` adds the item here. Qt throws a `TypeError`.
- `pop()` on the `children` of a `Flickable` or the `data` of an `ApplicationWindow` takes out its content item, as in Qt.
- `pop()` and `length` on the `contentData` of a finished `Container` (`SwipeView`, `TabBar`) take its items out, and it
  lists them. In Qt the items stay, and it lists only what is no item, like a `Timer`. Those of a `ScrollView` stay
  visible in both, but its `contentData` lists what was put in, where Qt's is always empty.
- `insertItem` at or before the current item of a `Container` keeps that one current, as rows of a `Repeater` do. In Qt
  `currentIndex` stays and is another item's, without a signal. Qt's `currentIndex` is that of the last item, not 0, at
  the start of a `TabBar` with a `Repeater` and an item after it.
- Rows of a `Repeater` that are added or moved after `moveItem` keep to their own rows. In Qt all items go back to the
  order that they were declared in.
- A `Repeater` that a script puts into a finished `Container` makes nothing that counts, and a `SwipeView` keeps a
  `contentWidth` of its own. In Qt it does and it doesn't.
- A `Container` doesn't count what a `Repeater` inside its own `contentItem` makes, and a `ListView` as its `contentItem`
  doesn't show the `contentModel`. In Qt it does both.
- A script-made item that only its parent shows ends with a script-made parent once no script has that. A JavaScript value
  of the item that leads back to the parent (`property var info: ({ owner: panel })`) keeps both for good. Qt ends them.
  An item that leads back to the script-made window it is in keeps both as well, as in Qt.
- Lists of Qt's own types take no `null` here. In Qt some do, such as `states`.
- [children_rect](quick/children_rect.qml) includes an invisible child's
  geometry and removes it when the child is reparented.
- [child_at_opacity](quick/child_at_opacity.qml) still hits the front item
  with zero opacity or disabled input.
- [anchor_clear](quick/anchor_clear.qml) keeps the width established by
  two anchors when the right one is removed.
- [visibility](quick/visibility.qml) notifies the child before the parent.
  An explicit child hide survives a parent hide/show cycle.
- An item that leaves its parent in its own `onVisibleChanged`, when it was
  hidden, stays counted by a binding on the old parent's `visibleChildren`.
  We tell that parent.
- A `Repeater` that makes or removes several rows tells of its parent's `visibleChildren` once, after all of them
  ([visible_children_move](quick/visible_children_move.qml)). Qt tells of each, so a binding that looks through all rows
  runs once more in every row for each of them. Until then, such as in a row's `Component.onCompleted`, a binding on
  `visibleChildren` has the value from before.
- A row that comes in between is told of when it is in its place. Qt tells while it is still the last child and not
  again, so a binding that looks for the last row finds the wrong one, or none. Neither tells of rows that the model moves.
- An item that is given a hidden parent, or that a handler hides or moves on meanwhile, is counted right by bindings on
  both parents' `visibleChildren`. Qt can keep counting it in the old one or twice in the new one.
- The new parent's `visibleChildren` is told of before the item's `parentChanged`, in Qt after it
  ([items_moved](quick/items_moved.qml)).

## Layouts

- [layout_row_both_fill](quick/layout_row_both_fill.qml) distributes 156
  available pixels as 62 and 94 for implicit widths 20 and 30. With
  [stretch factors 1 and 3](quick/layout_row_stretch.qml) the widths are
  35 and 121.
- [layout_stack_margins](quick/layout_stack_margins.qml) includes margins
  in the implicit size, yet the selected child still occupies 120 by 60.

- A layout in another one gets its items in place when that gives it a size, one on a hidden page not before
  ([layout_nested_places](quick/layout_nested_places.qml)).
- A stretch factor counts without `fillWidth` too: the cell grows, its item doesn't
  ([layout_stretch_fixed](quick/layout_stretch_fixed.qml)). Differs: with three items or more and different factors the
  shares are a few percent off.
- A cell ends at the whole pixel of the next one less the spacing, so that one can be a pixel longer than it needs
  ([layout_part_pixels](quick/layout_part_pixels.qml)).
- Where an item has a stretch factor, those without one don't grow, and a maximum counts for more than a larger minimum
  ([layout_factor_leaves_room](quick/layout_factor_leaves_room.qml)). The room it leaves goes to the last cell, whatever
  is in it ([layout_rest_to_last](quick/layout_rest_to_last.qml)). Differs: with a spacing of half a pixel a cell can be
  one pixel higher or lower.
- A nested layout with nothing visible in it has no largest size of its own: next to others in a row it gets no higher
  than they are, also with a `preferredHeight` ([layout_empty_nested](quick/layout_empty_nested.qml)). Those before it
  count at once, those after it can ask for more again. One with something in it takes a `width` of its own only as far
  as that can fill it ([layout_empty_among_others](quick/layout_empty_among_others.qml)).
- Of rows that several spans share, one that a span has given its limit grows only when no other can
  ([layout_overlapping_spans](quick/layout_overlapping_spans.qml)).
- An item with anchors in a layout is told of each time the layout reads its items again, and stays in its place there
  ([layout_anchored](quick/layout_anchored.qml), [layout_anchored_changes](quick/layout_anchored_changes.qml),
  [flexbox_anchored](quick/flexbox_anchored.qml)).
- Of the positioners only a `Flow`, and those from right to left, put their items back when their own size changes
  ([positioner_own_size](quick/positioner_own_size.qml)).
- Uniform cells are made equal before those over several of them get their room, so they needn't be equal in the end
  ([layout_uniform_cells](quick/layout_uniform_cells.qml)). Differs: something over several columns with nothing in
  them alone is placed by the first one's width in Qt, outside of the layout even.
- A layout that is moved puts its items back where they belong ([layout_moves](quick/layout_moves.qml)), and so does a
  change of a hidden one ([layout_hidden_child_changes](quick/layout_hidden_child_changes.qml)).
- A `Grid` from right to left starts from its last whole pixel, a `Row` or `Flow` from its width
  ([positioner_mirror_part_pixels](quick/positioner_mirror_part_pixels.qml)).
- A new `z` is nothing to a layout: what code wrote over a size stays ([layout_z_changes](quick/layout_z_changes.qml)).
- What a program has moved in a layout goes back with every change below that, and in a page with one of its stack, but
  not when only the layout around it changes ([layout_puts_back](quick/layout_puts_back.qml)).

## Views and input

- [listview_position_center](quick/listview_position_center.qml) creates
  four delegates for a three-row viewport. The final row is outside the
  visible rectangle.
- [focus_focus](quick/focus_focus.qml) shows that setting focus within an
  inactive scope need not activate that scope. [focus_force](quick/focus_force.qml)
  transfers active focus across the scope boundary.
- A PathView makes its items at once here, which Qt does over several frames,
  so its first signals come in another order.
- Rows that are removed leave `contentY` where it is, as long as it is within the new content: the rows that are
  left come to it ([listview_remove_offset](quick/listview_remove_offset.qml),
  [gridview_remove_places](quick/gridview_remove_places.qml)). Without any row left near it, Qt can go on with an
  empty view, or with an origin far off. Here the rows in sight are always made.
- Rows added at or before `currentIndex` move it, also while it has no item yet. Rows appended one by one after
  `currentIndex: 20` was set end at 49 with 30 of them, all at once at 20
  ([listview_current_before_rows](quick/listview_current_before_rows.qml)).
- With `highlightMoveDuration: 0` a view goes to its current item when the index is set or the item gets another
  size, not when the model changes ([listview_current_moves](quick/listview_current_moves.qml)).
- A view starts at its margins, and later changes of them only bound it
  ([views_start_with_margins](quick/views_start_with_margins.qml),
  [views_change_margins](quick/views_change_margins.qml)). A grid has as many columns as fit between them. Qt counts
  them again only some time after a margin changed, here at once.
- The first and the last row are shown with the header, the footer and the margins when they become current, but
  `positionViewAtIndex` goes to the row alone
  ([views_show_first_and_last](quick/views_show_first_and_last.qml)).
- Removed rows hear `onRemove` before new ones are made, and end after those
  heard `onAdd` ([views_remove_and_insert](quick/views_remove_and_insert.qml)).
- With another model, delegate or direction a view ends its rows, with
  `reuseItems` too ([views_end_or_pool](quick/views_end_or_pool.qml)).
- New rows above the first one in sight leave its line where it is in a
  GridView, new ones in its place push it on
  ([gridview_rows_come_above](quick/gridview_rows_come_above.qml)). Differs:
  after moves across the first row in sight Qt's grid can be a line further on.
- `originY` of a view from bottom to top is where its rows end, also when they
  don't fill it ([views_reversed_origin](quick/views_reversed_origin.qml)).
- A view without rows keeps an offset it is given, until its spacing or its
  cells' size changes ([views_empty_scrolled](quick/views_empty_scrolled.qml)).
  Differs: in Qt the origin of an empty view with `StrictlyEnforceRange` is
  that of its range, here that of its header.
- Differs: a row's handler that changes the model or scrolls the view while
  that makes its rows. Both end with all rows in line, but Qt can have dropped
  the change of the current index or show no rows until the next change.
- A list or grid that isn't told to follow its current item (`highlightFollowsCurrentItem: false`) stays where it is
  ([view_does_not_follow](quick/view_does_not_follow.qml)).
- A view that gets smaller stays where it is, also when its current row is no longer in sight then. On its way to that
  row it goes on to where the new size wants it ([view_resized_with_current](quick/view_resized_with_current.qml),
  [view_resized_on_its_way](quick/view_resized_on_its_way.qml)).
- A view tells of its index, its item and then its count when rows bring a current one, and of its count first when it
  waited for a row that comes now ([listview_index_and_count](quick/listview_index_and_count.qml),
  [listview_no_index](quick/listview_no_index.qml)). A list or grid tells of its count for each new model, also when it
  is the same, a PathView only when it differs ([view_counts_new_model](quick/view_counts_new_model.qml)).
- A row that moved and is removed in one go doesn't hear `onRemove`, and has no `remove` transition
  ([listview_moved_and_removed](quick/listview_moved_and_removed.qml)).
- With uneven rows `positionViewAtEnd()` ends a few pixels short, as in Qt: it goes by the end that is guessed before the
  last rows are there ([listview_ends_uneven](quick/listview_ends_uneven.qml)).
- [listview_section_reuse](quick/listview_section_reuse.qml): which of several
  waiting section labels is used again after a jump isn't Qt's choice here.
- [keys_bubble](quick/keys_bubble.qml) starts the general handler with
  accepted false. The Return-specific handler in [keys_specific](quick/keys_specific.qml)
  starts with accepted true. [keys_forward](quick/keys_forward.qml)
  delivers to the forwarding target before the local handler.
- An item that leaves its window is on no screen, but nobody who reads its
  `Screen` is told, only when it comes into one again. Before its first window
  it is on the first screen ([screen_attached](quick/screen_attached.qml)).
- `text` of a `TextEdit` in Markdown marks what is bold by itself, also when its `font` is bold
  ([rich_edit_bold_font](text/rich_edit_bold_font.qml)): `a **b** c`. Qt says so if `text` was read before the font
  changed, and as `getFormattedText`. Otherwise it writes the item's own font into the text too: `**a b c**`.
- Rich text whose `<body>` or `<html>` names the font that the item has, as `text` and saved files do, follows that font
  when it changes. In Qt it keeps the one it was written with, so `font.bold` does nothing to a text that was loaded.
  A word that was bold by itself isn't told from the rest in a text written while the item's font was bold, here as in Qt.
- `cursorSelection.font` fixes only what differs from the item's font. Qt fixes family, size and all else with it, so
  there an italic word stays small when `font.pixelSize` grows. Here it grows along.
- What is bold, italic, underlined, struck out or in another family by itself can be told from the item's font. An
  overline, spacing and capitals can't: these go when the item's font has the same and changes back.

### Rows that come and go

`cargo xtask rows` compares programs with views whose rows change in every step. What it still finds is noted here. None
of it was seen in the calendar, Files or the shell.

Seen by an app, in about one program of a hundred:

- After a jump or a removal near the end Qt can leave a gap at the top of a list, until it scrolls: a row that is partly
  in sight isn't made. Here it always is. Mostly with rows of several sizes.
- A list with uneven rows that jumps to a place by its offset lands up to a few pixels elsewhere, as both guess the rows
  between.
- A scrolled grid of which many shown rows are reversed, shuffled or replaced in one go can go on at another line. With
  one row, a filter, a search or rows changed in place it is Qt's, but for about one update in a hundred.
- A list whose highlight moves at once stays where it is when several rows before the current one come at once. Qt
  sometimes goes along.
- `positionViewAtIndex` in a grid can leave `atYBeginning` and `atYEnd` false in Qt when rows change with it.
- When all rows get another height at once the view goes on to its current row, and ends some pixels apart. In Qt that
  row can stay partly out of sight.
- A list with `SnapToItem` that several calls move or change before the next frame can rest at another row, or with its
  header out of sight. Each of them alone does as in Qt.
- An empty view keeps the index it was given when rows only come and go. In Qt the next rows then start from where those
  would have moved it, but only when they come before the next frame.
- An index beyond the rows moves with rows that come and go in one go, Qt then leaves it.
- `StrictlyEnforceRange` and `ApplyRange` while rows come and go: with a range larger than the row the view can rest
  elsewhere in it, and without a current item Qt's offset is the begin of the range. `positionViewAtIndex` in a strict
  range can choose the row beside Qt's.
- `ListView.BottomToTop` with uneven rows or another height in the same go: up to a row's height elsewhere.
- Rows used again (`reuseItems`) show what they had before in Qt when another model comes. Here they show the new rows.

Not seen, only in the order of signals or in numbers:

- When rows are made and end, and which pooled one is used again. A grid that is scrolled makes new rows from the last
  to the first in Qt, and all that were inserted, also those out of sight. Rows of `cacheBuffer` come at other times.
- The order of `onAdd` among several rows, and whether a row that ends hears of another index first.
- `originY` after a jump back to the start: Qt can go on counting from the place it guessed. The rows look the same.
- `contentHeight` of uneven rows, a guess from those that are there.
- The highlight of a current row that is out of sight, and in Qt a frame later than the row when that comes back.
- `returnToBounds()`, `contentY` and a new `model` with changes of the old one not laid out yet: how often `count` and
  `add` are told.
- Places of half a pixel.

## Controls

- [button_checkable](controls/button_checkable.qml) sets down before
  pressed, clears down before changing checked, then emits toggled,
  released and clicked in that order.
- [slider_step](controls/slider_step.qml) preserves the assigned 3 with a
  step of 2, while valueAt(0.35) snaps to 4.
- [tabbar](controls/tabbar.qml) keeps the selected tab when it moves and
  updates currentIndex to follow it.
- The fonts are those of the first module of controls that is imported
  ([font_first_style](controls/font_first_style.qml)). An item that moves
  within its window leaves the fonts of the controls in it as they were; one
  that comes into another window doesn't
  ([font_moved](controls/font_moved.qml)). A ComboBox gives its font to the
  popup of its style, not to one of yours
  ([font_popup_owners](controls/font_popup_owners.qml)).
- Differs: an error thrown in `nextCheckState`, `textFromValue` or `valueFromText`, or in the getter of a
  `TableModelColumn`, is a warning here. Qt says nothing.

## Animation and states

- [animation_natural](animation/animation_natural.qml) emits stopped,
  runningChanged(false), then finished. [animation_stop](animation/animation_stop.qml)
  omits finished. With [alwaysRunToEnd](animation/animation_finish_on_stop.qml)
  running becomes false well before stopped.
- [animation_zero](animation/animation_zero.qml) runs to completion before
  start() returns, with no observed runningChanged(true).
- [state_relative](animation/state_relative.qml) keeps evaluating the
  expression in the state. [state_explicit](animation/state_explicit.qml)
  evaluates once. Both restore the entry binding when leaving the state.
- [transition_order](animation/transition_order.qml) runs the first script
  before the transition reports running. The unanimated y change is
  already visible by the time the state assignment returns.
- [spring_samples](animation/spring_samples.qml) records the first three
  change notifications. [smoothedanimation](animation/smoothedanimation.qml)
  covers endpoints because intermediate values varied between runs.
- After a stall of several loops an animation runs the rest of the loop it was in, then the one it is in by now, or the
  last one if it is over. The loops between are left out with their scripts and handlers, and it goes on where the clock
  says ([missed_loops](animation/missed_loops.qml)). A single NumberAnimation or PathAnimation doesn't even set the end
  of a loop it passes. What takes no time has one loop, whatever `loops` says ([zero_loops](animation/zero_loops.qml)),
  and a child with `loops: 0` takes none ([loops_none](animation/loops_none.qml)).
- An implicit `from` is read anew in the next loop of the whole animation, but not by what ends in the frame that loop
  begins in or has loops of its own, however deep it is, and not in the loops of an inner group or in a Transition
  ([loops_from](animation/loops_from.qml)).
- Differs: a stall is a frame of more than 48 ms here. In a shorter one the scripts of every loop run. Qt does that as
  long as nothing but pauses runs ([sequential_loops](animation/sequential_loops.qml)), and else runs two a frame at most.
- Differs: an animation that a stall kept from ever starting begins at the current value here. Qt begins at 0.
- Differs: Qt starts a loop with an Animator in it one or two frames after the last.
- Each loop of a SpringAnimation at its target runs the scripts after it ([loops_none](animation/loops_none.qml)), here
  one loop a frame, in Qt every second or third. Differs: with a SmoothedAnimation Qt runs the scripts of all but the
  first and last loop twice, and an endless one with a `from` moves only once. A group with a spring of `loops: 0` stands
  still forever in Qt.
- An animation with `loops: 0` that plays by itself does nothing and runs until it is stopped. In a group, a Behavior or
  a Transition it is over at once ([loops_none_whole](animation/loops_none_whole.qml)). Differs: a Behavior with a
  SmoothedAnimation or SpringAnimation of `loops: 0` stays `running` in Qt. None of them moves the value.
- An AnimationController covers one loop of its animation, whatever `loops` says. A script runs when `progress` goes past
  it, in either direction ([controller_scripts](animation/controller_scripts.qml)). Differs: here the scripts run after the
  values are there, each once a step. On the way back what lies behind the new place keeps its value, where Qt puts it to
  its `from`. Back from the end Qt begins anew and runs the scripts before `progress`, and here those behind it run. With
  an endless animation inside a group Qt's controller does nothing, and here that one counts as one loop.
- Busy bars and BusyIndicators rest while they, an item they are in or their window is hidden, also in a window that was
  never shown. A bar that is only clipped or scrolled away goes on. Differs: the bar of Fusion goes on in a hidden or
  never shown window in Qt. A ShaderEffectSource here also shows an item of another window, where Qt refuses, and
  one that rests stands still in it.
- Another state that is asked for while one is being applied is refused with a warning
  ([state_write_refused](animation/state_write_refused.qml)). For an item's own `state` it names the item and its place,
  where Qt says `<Unknown File>`. An item without `states` takes it here, and Qt refuses that too.

## Asynchronous construction

- [repeater_async](creation/repeater_async.qml) creates a Repeater inside
  an asynchronous Loader. Its content reports count 3 before any delegate
  completes. Delegate completion and itemAdded then run in order 2, 1, 0,
  the reverse of [repeater_order](creation/repeater_order.qml).

## Who gets the pointer

The cases of `grabs` have drag, tap and hover handlers in, on and beside mouse
areas in lists, as the apps do. 6.8.3 and 6.12.1 agree but where said.

- A list needs two moves past the threshold to take the point from what has
  it. [list_area_drag](grabs/list_area_drag.qml): a DragHandler inside the
  MouseArea of a row is first with the mouse.
- A list that took the point loses it again to a DragHandler beside or below
  the area ([handler_row_drag](quick/handler_row_drag.qml),
  [list_above_drag](grabs/list_above_drag.qml),
  [list_beside_drag_forbid](grabs/list_beside_drag_forbid.qml),
  [app_file_rows_mouse](grabs/app_file_rows_mouse.qml)): it starts to scroll
  and stops, and the handler drags. In 6.8 the list kept it.
- [touch_area_drag](grabs/touch_area_drag.qml) is recorded with 6.12. In 6.8 a
  finger's grab goes back and forth between list and handler with each move.
- [mouse_hover_nested](quick/mouse_hover_nested.qml): 6.8 tells an area that it
  was left when it looks for what is under the mouse, 6.12 after all others
  have heard of the move.
- [touch_limits](quick/touch_limits.qml): a finger that waited for others
  starts at 0, 0 in 6.12 and where it was put in 6.8.
- An active DragHandler keeps the lists around from taking the point, unless
  it's in a MouseArea without `drag.target`.
- A passive grab of a TapHandler or DragHandler hides a mouse press from the
  items behind, though not from their handlers. PointHandler, PinchHandler and
  HoverHandler don't, nor does any of them hide a touch.
- Any handler makes its item take every mouse button. A Button then follows a
  right press without `pressed()`
  ([button_right](controls/button_right.qml)), delegates let it through
  ([delegate_right](controls/delegate_right.qml)).

## Dragging values

- With the mouse a Slider, Dial or RangeSlider has the point from the press on.
  A finger must first go `touchDragThreshold` along it, and a list may take it
  until then ([flick_slider_touch](controls/flick_slider_touch.qml)). A tap
  still moves a Slider, but no Dial ([dial_touch_tap](controls/dial_touch_tap.qml)).
- A Dial isn't let through between its ends unless it wraps, and tells `moved`
  at the release when it was asked to go there ([dial_round](controls/dial_round.qml)).
- A TextField with a handler for `pressAndHold`, and any field under a finger,
  gets its caret and focus only at the release or once it's dragged sideways
  ([field_press_hold](controls/field_press_hold.qml)).
