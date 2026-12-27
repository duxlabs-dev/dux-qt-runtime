# Third-party plugins

Loads the plugins of the shell's public registry in dux-shell, on Qt and on ours, and compares what they show, print and
leave behind. Nothing of them is in this repository.

```bash
D=~/dux-rune/plugin-data W=~/dux-rune/plugin-runs
python3 collect.py $D                 # the registry and its repositories, without running anything
python3 run.py $D $W                  # every plugin on both: the bar, popout, settings, control centre, launcher, dash,
                                      # desktop, reloading and disabling, with pictures ($W/{qt,ours}/<id>)
python3 run.py $D $W portWatch        # only some
python3 run.py $D $W --files          # loads each document of a plugin, also those that nothing opens
python3 run.py $D $W --left           # switches it on and off six times: objects, timers, calls and memory after that
python3 report.py $W > plugins.md     # what works as on Qt, by plugin; needs OpenCV and NumPy
python3 run.py $D $W --use            # clicks, types, scrolls and changes settings, at the same places on both
python3 used.py $W                    # and where the two then show, say, call or save something else
python3 uses.py …                     # types, properties and language features that the apps don't use
```

`--rounds DIR…` gives report.py the results of further runs, in a work folder of their own: a plugin counts as equal if
any two runs of the engines are. Clocks, animations and which window has the keyboard differ between two runs on Qt too.
`REST=2` waits longer before each picture.

With `--use` the first run of Qt looks for what can be clicked and typed into, through the walks' probe in each window, and
writes down what it does; all others do the same. `--turn 2` runs both once more: what two runs of an engine don't have in
common is no difference then, so give `used.py --turns 2`.

Plugins are untrusted. Each batch runs in a container without a network, capabilities or a writable system, as an
ordinary user with a home that is thrown away. The commands they call are stubs that only write down the call
([stub.rs](stub.rs)). Files are copied without the right to execute them, and without links that lead out.

[inside.py](inside.py) drives one shell there, in a sway without a screen, through [Probe.qml](Probe.qml), which is
added to a copy of the shell's configuration. Both engines run with `QS_DISABLE_RENDER_CONTROL=1`: without a graphics
card Qt can't draw into buffers of its own, and the shell sizes its windows by whether it does.

It needs Docker, a build of Quickshell on Qt 6.12.1 in `ref/plugins-oracle`, sway and grim (`SWAY_PREFIX`),
`inject` for a keyboard, built as [the apps README](../apps/README.md) says and expected at
`$APP_TOOLS/in/release/inject`, and for `--use` the driver of the walks (`WALKDRIVE`). The date
stands still ([clock.rs](clock.rs)). Runs write their process to
`$W/<engine>.pid`; stop one by that, never by name.
