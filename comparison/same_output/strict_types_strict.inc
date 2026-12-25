<?php
declare(strict_types=1);
function return_strictly(int $given_value): int|string { return $given_value . ''; }
function call_from_strict(int $given_value): float { return add_strict($given_value, $given_value); }
