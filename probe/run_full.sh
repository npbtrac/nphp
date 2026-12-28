#!/bin/bash
cpu=$(grep -m1 "model name" /proc/cpuinfo | sed 's/.*: //'); echo "CPU $cpu"
case "$cpu" in *9V45*|*6975P*) ;; *) echo "not one to look at"; exit 0;; esac
sudo sysctl -q kernel.perf_event_paranoid=-1 kernel.kptr_restrict=0
gcc -O2 -w -o smp smp.c; gcc -O2 -w -o pst pst.c; chmod +x nphp
ls /sys/bus/event_source/devices
python3 time.py
for f in script-epic-18 script-epic-20 script-epic-21; do echo "C i $f $(./pst ./nphp s/$f.php 2>&1 | tr '\n' ' ')"; echo "C c $f $(./pst ./$f.bin 2>&1 | tr '\n' ' ')"; done
python3 hist.py i18 12 ./nphp s/script-epic-18.php
python3 hist.py c18 20 ./script-epic-18.bin
