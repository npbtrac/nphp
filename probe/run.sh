#!/bin/bash
cpu=$(grep -m1 "model name" /proc/cpuinfo | sed 's/.*: //'); echo "CPU $cpu"
gcc -O2 -w -o micro micro.c && ./micro
