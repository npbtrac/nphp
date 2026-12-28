#!/bin/bash
cpu=$(grep -m1 "model name" /proc/cpuinfo | sed 's/.*: //'); echo "CPU $cpu"
case "$cpu" in *9V45*|*6975P*) ;; *) echo "not one to look at"; exit 0;; esac
chmod +x nphp-*; python3 time_ab.py
