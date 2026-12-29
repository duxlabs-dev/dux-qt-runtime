# Motion

Run `python3 motion/run.py` from the walks directory. An optional argument selects shell, files or calendar.
The default build is `$WALK_DIR/bin/ours`. Set `MOTION_BUILD` to another name in that directory for a comparison.
Use the same walk setup, with its corresponding lib directory. Each app, client and camera runs inside the walk guard.
The lock belongs to the nested compositor. The OSD probe calls show on the shell's own OSD.

The reference in qt.json comes from a guarded run on Qt 6.12.1 at 1920 × 1200 with the fixture's default settings.
To record a candidate reference, run setup with both runtimes and set MOTION_BUILD=qt. Review each movie before
copying the entries from motion.json without their raw curve. The camera timestamps each sampled frame in compositor
time, including the picture before the trigger. Time zero precedes the input or IPC call. The OSD exit uses the
same origin as entry. We split its hold in the middle.

For each crop the endpoint distance is the mean absolute RGB difference. The change in distance from the two
endpoints measures progress. Any excess over the direct distance measures colours outside the per-channel
endpoint interval. This catches a single wrong frame even in a short fade. The reference already includes changes
from scaling, text and icons. Files measures the list separately from the independently loaded preview.

Start and duration in ms use the 8% and 92% crossings. Ten samples hold the latest frame on that interval.
The interval may begin one frame earlier or later, since the refresh decides which picture first passes 8%.
In the normal and one-third CPU films a cold launcher took over a second to draw, frames skipped up to an entire
fade, and the OSD began closing around 2 s. Allow extra startup time and skipped samples, with a tighter check on
backwards motion (18% beyond Qt) and out-of-range colour (22% of the endpoint distance beyond Qt). The old unlock
jumped back 100%. The protocol check catches the same error when Sway shows only the final commit of a refresh.
