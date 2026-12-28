#!/bin/bash
cpu=$(grep -m1 "model name" /proc/cpuinfo | sed 's/.*: //'); echo "CPU $cpu"
case "$cpu" in *9V45*|*6975P*) ;; *) echo "not one to look at"; exit 0;; esac
grep -m1 -o 'perfctr_core\|arch_perfmon' /proc/cpuinfo | sed 's/^/PMU /'; ls /sys/bus/event_source/devices | tr '\n' ' ' | sed 's/^/DEV /'; echo
chmod +x nphp-*; python3 time_ab.py
python3 time_parts.py ./nphp-new . | sed 's/^P/P new/'
