import os


def fastest():
    """The cores that clock the highest: on others the same work takes up to twice as long."""
    def clock(c):
        try:
            return int(open(f"/sys/devices/system/cpu/cpu{c}/cpufreq/cpuinfo_max_freq").read())
        except OSError:
            return 0
    cores = {c: clock(c) for c in os.sched_getaffinity(0)}
    return {c for c, hz in cores.items() if hz == max(cores.values())}
