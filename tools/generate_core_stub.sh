#!/bin/bash
# Writes the Core extension's stub without the classes nphp's engine
# declares itself (see crates/nphp_ext_core). Run it in the test environment
# image, so the build constants (PHP_BINARY, DEFAULT_INCLUDE_PATH, ...) are
# the reference PHP's: tools/run_in_docker.sh tools/generate_core_stub.sh
set -euo pipefail
cd "$(dirname "$0")/.."
engine_class_items=(
    AllowDynamicProperties ArgumentCountError ArithmeticError ArrayAccess Attribute BackedEnum
    BadFunctionCallException BadMethodCallException Closure CompileError Countable Deprecated
    DivisionByZeroError DomainException Error ErrorException Exception Fiber FiberError Generator
    InvalidArgumentException Iterator IteratorAggregate LengthException LogicException NoDiscard
    OutOfBoundsException OutOfRangeException OverflowException Override ParseError RangeException
    ReturnTypeWillChange RuntimeException SensitiveParameter Serializable Stringable Throwable
    Traversable TypeError UnderflowException UnexpectedValueException UnhandledMatchError UnitEnum
    ValueError stdClass
)
skip_argument_items=()
for class_name in "${engine_class_items[@]}"; do
    skip_argument_items+=(--skip-class "$class_name")
done
php tools/generate_extension_stub.php "${skip_argument_items[@]}" Core > crates/nphp_ext_core/src/core.stub.php
