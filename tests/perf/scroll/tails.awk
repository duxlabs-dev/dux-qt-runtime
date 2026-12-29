# gawk -f tails.awk trace ...
BEGIN { print "trace frames p99_ms worst_ms busy_ms turn_cpu_ms events content_ms" }
BEGINFILE { delete frames; n = busy = cpu = events = content = 0 }
$1 == "T" {
    if ($3 - $2 > busy) busy = $3 - $2
    if ($4 > cpu) cpu = $4
    if ($5) frames[++n] = $5
    if ($6) events = $6
    for (i = 7; i <= NF; i++) {
        split($i, pair, ":")
        if (window && pair[1] == window && pair[2] >= (texts ? texts : 1) && !content)
            content = $3
    }
}
ENDFILE {
    if (!n) { print FILENAME, "no frames" > "/dev/stderr"; exit 1 }
    asort(frames)
    printf "%s %d %.3f %.3f %.3f %.3f %d %s\n", FILENAME, n, frames[n-int(n/100)]/1e6,
        frames[n]/1e6, busy/1000, cpu/1e6, events, content ? sprintf("%.3f", content/1000) : "-"
}
