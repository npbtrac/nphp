#!/bin/bash
# image.sh: main and the branch built in the comparison image, timed by CI's own test and by time_image.py
cpu=$(grep -m1 "model name" /proc/cpuinfo | sed 's/.*: //'); echo "CPU $cpu"
case "$cpu" in *9V45*) ;; *) echo "not one to look at"; exit 0;; esac
R=$PWD; P=$R/probe
for b in main plain; do
  ref=$([ $b = main ] && echo origin/main || echo 2bf79c5a84af580b4f1a25ccc1bf074f25d11389)
  git worktree add -f $R/w-$b $ref > /dev/null 2>&1; cd $R/w-$b
  python3 - <<'P'
p='crates/nphp/tests/php_comparison_test.rs'; t=open(p).read()
o='        let script_text =\n            std::fs::read_to_string(comparison_folder.join(source_name))'
assert t.count(o)==1
open(p,'w').write(t.replace(o,'        if !std::env::var("ONLY").is_ok_and(|names| names.split(\' \').any(|name| source_name == name)) {\n            continue;\n        }\n'+o))
P
  docker run --rm -v "$PWD:/work" nphp-comparison cargo test --release --test php_comparison_test --no-run > ../b-$b.log 2>&1 || tail -20 ../b-$b.log
  cp target/release/nphp $P/nphp-image-$b
done
cd $P; chmod +x nphp-*; python3 time_image.py
for i in 1 2 3 4; do for b in main plain; do cd $R/w-$b
  docker run --rm --cap-add SYS_PTRACE -e ONLY="script-epic-17.php script-epic-18.php script-epic-20.php" -v "$PWD:/work" nphp-comparison cargo test --release --test php_comparison_test -- --ignored --nocapture 2>/dev/null | awk -v b=$b '/^script-/{n=$1} /average time/{print "T",b,n,$1,$5,$8,$10}'
done; done
