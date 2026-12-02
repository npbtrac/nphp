#!/bin/bash
# Writes the SPL extension's stub (see crates/nphp_ext_spl), leaving out
# the classes nphp's engine declares itself (the SPL exceptions) and the
# SPL classes nphp doesn't have yet: remove a class from
# not_yet_class_items when its methods are written. Run it in the test
# environment image: tools/run_in_docker.sh tools/generate_spl_stub.sh
set -euo pipefail
cd "$(dirname "$0")/.."
engine_class_items=(
    BadFunctionCallException BadMethodCallException DomainException InvalidArgumentException
    LengthException LogicException OutOfBoundsException OutOfRangeException OverflowException
    RangeException RuntimeException UnderflowException UnexpectedValueException
)
not_yet_class_items=(
    AppendIterator ArrayIterator ArrayObject CachingIterator CallbackFilterIterator
    DirectoryIterator EmptyIterator FilesystemIterator FilterIterator GlobIterator
    InfiniteIterator IteratorIterator LimitIterator MultipleIterator NoRewindIterator
    ParentIterator RecursiveArrayIterator RecursiveCachingIterator RecursiveCallbackFilterIterator
    RecursiveDirectoryIterator RecursiveFilterIterator RecursiveIteratorIterator
    RecursiveRegexIterator RecursiveTreeIterator RegexIterator SplDoublyLinkedList SplFileInfo
    SplFileObject SplFixedArray SplHeap SplMaxHeap SplMinHeap SplObjectStorage SplPriorityQueue
    SplQueue SplStack SplTempFileObject
)
skip_argument_items=()
for class_name in "${engine_class_items[@]}" "${not_yet_class_items[@]}"; do
    skip_argument_items+=(--skip-class "$class_name")
done
php tools/generate_extension_stub.php "${skip_argument_items[@]}" spl > crates/nphp_ext_spl/src/spl.stub.php
