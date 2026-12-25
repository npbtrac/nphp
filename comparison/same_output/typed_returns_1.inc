<?php
function describe_value(mixed $shown_value): string {
    return match (true) {
        $shown_value === null => 'null',
        $shown_value === true => 'true',
        $shown_value === false => 'false',
        $shown_value === (array) $shown_value => 'array of ' . count($shown_value),
        $shown_value === '' . $shown_value => "'" . $shown_value . "'",
        $shown_value === 0.0 + $shown_value => 'float ' . $shown_value,
        default => 'int ' . $shown_value,
    };
}
