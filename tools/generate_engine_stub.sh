#!/bin/bash
# Writes the stub of the interfaces nphp's engine declares itself before
# any extension loads (see crates/nphp_vm/src/engine.stub.php): their
# abstract methods, with PHP's tentative return types, so a class that
# implements one is checked as PHP checks it. Run it in the test
# environment image: tools/run_in_docker.sh tools/generate_engine_stub.sh
set -euo pipefail
cd "$(dirname "$0")/.."
engine_interface_items=(
    Traversable Iterator IteratorAggregate ArrayAccess Countable Serializable Stringable
    UnitEnum BackedEnum
)
only_argument_items=()
for interface_name in "${engine_interface_items[@]}"; do
    only_argument_items+=(--only-class "$interface_name")
done
php tools/generate_extension_stub.php "${only_argument_items[@]}" Core > crates/nphp_vm/src/engine.stub.php
