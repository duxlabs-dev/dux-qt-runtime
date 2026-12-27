Rune for Dux Shell
==================

Rune runs the interface of Dux Shell (DMS) without Qt. It takes the place of one
library, libdux-qt-runtime.so.0. Your shell, its settings and your packages stay
as they are.

You need
  - x86_64 Linux with glibc 2.36 or newer (Debian 13, Ubuntu 24.04, Fedora 43, Arch)
  - Dux Shell 2.2 or newer, already working
  - a Vulkan driver and its loader (libvulkan1, vulkan-loader or vulkan-icd-loader)
  - fontconfig. GStreamer with its base and good plugins, for video and sounds.

Unpack the archive where it can stay, for example in ~/.local/opt, and run the
commands below in its folder. The path must have no spaces.


TRY IT

Start a nested compositor from your running shell, for example `niri` in a
terminal. In a terminal inside it:

    bin/dux-rune-try dms

It uses copies of your settings. Ctrl+C ends it and removes them. Sound, desktop
portals, system services and what your compositor offers, such as its overview, are
not connected in there. Commands you start from it can still change your files.


USE IT

    bin/dux-rune-use on

This checks that your dms can load the library, writes one file,
~/.config/systemd/user/dms.service.d/zz-dux-rune.conf, and restarts the shell.
If the shell does not stay up, it takes the file away and starts it as before.
Without a dms service it changes nothing and prints the line to start the shell with.
Dux Files and Calendar use Rune too when you open them from this shell.

    bin/dux-rune-use status

says which library is in use.


GO BACK TO QT

    bin/dux-rune-use off

Your settings stay. If the shell does not come up at all, switch to a text console
with Ctrl+Alt+F3, log in and run the same command.

If this folder is gone, your shell starts with Qt by itself. To clean up, or to go
back by hand, delete the file that dux-rune-use wrote, then:

    systemctl --user daemon-reload
    systemctl --user restart dms


NIXOS

There the library is part of the package. Use one of these in your configuration,
with the path of this folder, then rebuild (with a flake add --impure):

  Nixpkgs' module:
    programs.dux-shell.package = import /path/to/folder/nix { inherit pkgs; };
  The shell's own flake:
    programs.dank-material-shell.duxQtRuntime.package =
      (import /path/to/folder/nix { inherit pkgs; }).runtime;

Go back with: sudo nixos-rebuild switch --rollback


KNOWN TO BE MISSING

  - Capture from a camera. The plugins handMirror and retroViseur and the preview
    of obsbot4linuxDux do not work.
  - QtQuick.LocalStorage. The plugin devLauncher does not work.
  - In SVG pictures, fonts and sizes that a style sheet sets for text, text along a
    path and coloured emoji. Other text is drawn.
  - Text has grey edges where Qt draws coloured ones. This is on purpose.
  - The login screen (dux-greeter) keeps using Qt.


WHEN SOMETHING IS WRONG

Check first whether it also happens after `dux-rune-use off`. Then send this to
the person you have the archive from:

  - what you did, what you expected and what happened, with a screenshot
  - the name of this folder, your distribution, compositor and graphics card
  - the output of `bin/dux-rune-use status` and `dms doctor`
  - the log: journalctl --user -u dms -b > dms-log.txt
  - after a crash: coredumpctl info > crash.txt

Read these files before you send them. They can name you, your files, your
networks and your devices.


LICENCE

Copyright (c) 2026 Dux Labs.
Parts are ported from dux-qt-runtime, based on quickshell.
  dux-qt-runtime copyright (c) 2026 Avenge Media LLC
  quickshell copyright (c) 2024-2026 outfoxxed and quickshell contributors

LGPL-3.0-only. See share/dux-qt-runtime/LICENSE and the GPLv3 terms it
incorporates in LICENSE-GPL.
The licences of what is built in are in THIRD_PARTY_NOTICES.txt there. You may
replace the library with your own build of the same name.
