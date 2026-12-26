"""Private homes and invented fontconfig presets. Pass the dux-rune test executable."""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import fallback

cases = [
    ("reading", "serif", "Paper",
     """<alias binding="strong"><family>serif</family><prefer><family>Liberation Serif</family></prefer></alias>"""),
    ("terminal", "monospace", "0201",
     """<alias><family>monospace</family><prefer><family>Terminal Uninstalled</family></prefer>
       <accept><family>Liberation Mono</family></accept><default><family>DejaVu Sans Mono</family></default></alias>"""),
    ("desktop", "sans-serif", "Window",
     """<match><test name="family" qual="any" compare="eq"><string>sans-serif</string></test>
       <edit name="family" mode="prepend" binding="strong"><string>Liberation Sans</string></edit></match>"""),
    ("symbols", "emoji", "😀",
     """<alias><family>emoji</family><prefer><family>Noto Color Emoji</family></prefer></alias>"""),
    ("regional", "sans-serif", "東京",
     """<match target="pattern"><test name="lang" compare="contains"><string>ja</string></test>
        <test name="family"><string>sans-serif</string></test>
        <edit name="family" mode="assign" binding="same"><string>Noto Sans CJK JP</string></edit></match>"""),
    ("append", "sans-serif", "Window",
     """<match><test name="family" qual="all" compare="not_eq"><string>serif</string></test>
        <edit name="family" mode="append" binding="same"><string>DejaVu Sans</string></edit></match>"""),
    ("remove", "sans-serif", "Status",
     """<alias binding="strong"><family>sans-serif</family><prefer><family>DejaVu Serif</family><family>Liberation Sans</family></prefer></alias>
        <match><test name="family" compare="contains"><string>DejaVu</string></test>
        <edit name="family" mode="delete"/></match>"""),
    ("filtered", "sans-serif", "Status",
     """<selectfont><rejectfont><glob>/usr/share/fonts/truetype/dejavu/*</glob></rejectfont>
       <acceptfont><glob>/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf</glob></acceptfont></selectfont>
       <alias><family>sans-serif</family><prefer><family>DejaVu Sans</family><family>DejaVu Sans Mono</family><family>Liberation Sans</family></prefer></alias>"""),
    ("family", "serif", "Headlines",
     """<selectfont><rejectfont><pattern><patelt name="family"><string>DejaVu Serif</string></patelt></pattern></rejectfont>
       <acceptfont><pattern><patelt name="family"><string>Liberation Serif</string></patelt></pattern></acceptfont></selectfont>
       <alias><family>serif</family><prefer><family>DejaVu Serif</family><family>Liberation Serif</family></prefer></alias>"""),
    ("private", "sans-serif", "Private",
     """<reset-dirs/><dir prefix="xdg">my-fonts</dir>
        <alias><family>sans-serif</family><default><family>Liberation Mono</family></default></alias>"""),
]


def run(test):
    catalog = fallback.catalog()
    failed = []
    with tempfile.TemporaryDirectory() as tmp:
        for key, family, text, rules in cases:
            home = Path(tmp) / key
            cfg = home / ".config/fontconfig"
            data = home / ".local/share/my-fonts"
            data.mkdir(parents=True)
            (cfg / "conf.d").mkdir(parents=True)
            shutil.copy("/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf", data)
            (home / "fonts.conf").write_text("""<fontconfig>
              <dir>/usr/share/fonts</dir><cachedir prefix="xdg">fontconfig</cachedir>
              <include prefix="xdg">fontconfig/conf.d</include>
              <include prefix="xdg">fontconfig/fonts.conf</include></fontconfig>""")
            (cfg / "fonts.conf").write_text("""<fontconfig>
                <include ignore_missing="yes" prefix="xdg">fontconfig/local.conf</include>
                </fontconfig>""")
            if key == "private":
                (cfg / "conf.d/01-invalid.conf").write_text("<fontconfig><broken>")
            (cfg / "conf.d/55-personal.conf").write_text("<fontconfig>"+rules+"</fontconfig>")
            probe = home / "inputs"
            probe.write_text("400\t"+text+"\n")
            env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home/".config"),
                       XDG_DATA_HOME=str(home/".local/share"), XDG_CACHE_HOME=str(home/".cache"),
                       FONTCONFIG_FILE=str(home/"fonts.conf"), PROBE=str(probe), PROBE_FAMILY=family,
                       QT_QPA_PLATFORM="offscreen", LC_ALL="ja_JP.UTF-8" if key=="regional" else "en_US.UTF-8")
            qt = subprocess.check_output([sys.executable, fallback.__file__, "qt"], env=env, text=True)
            rune = subprocess.check_output([test, "probe_fallback", "--ignored", "--nocapture"], env=env, text=True)
            ids = qt.split("\t")[0], rune.split("RUN\t")[1].split("\t")[0]
            labels = ["+".join(sorted({n for h in row.split(",") for n in catalog.get(h,[h])})) for row in ids]
            print(key, family, text, *labels, sep=" | ")
            if labels[0] != labels[1]:
                failed.append(key)
    if failed:
        raise SystemExit(f"mismatches {failed}")


if __name__ == "__main__":
    run(sys.argv[1])
