<?php
// Tables of a few keys that are emptied and filled again with the same
// string key: it is taken out, then a whole number is added or taken out,
// then the string is added again. Where each key goes depends on numbers
// that differ each time a script starts, so this has many turns.
$wrong_count = 0;
for ($key_number = 1; $key_number < 400; $key_number++) {
    // The number is added between: the string must not take its place.
    $known_items = [];
    for ($turn_number = 0; $turn_number < 3; $turn_number++) {
        $known_items[$key_number] = $key_number;
        $known_items['name' . $key_number] = 'text';
        $wrong_count += count($known_items) != 2;
        unset($known_items[$key_number]);
        $wrong_count += !isset($known_items['name' . $key_number]);
        unset($known_items['name' . $key_number]);
        $wrong_count += count($known_items);
    }

    // The number is taken out between: the string must be found where it
    // went, and added only once.
    for ($turn_number = 0; $turn_number < 3; $turn_number++) {
        $known_items[$key_number] = $key_number;
        $known_items['name' . $key_number] = 'text';
        unset($known_items['name' . $key_number]);
        unset($known_items[$key_number]);
        $known_items['name' . $key_number] = 'again';
        $known_items['more'] = 1;
        $wrong_count += ($known_items['name' . $key_number] ?? '') !== 'again';
        $known_items['name' . $key_number] = 'once';
        $wrong_count += count($known_items) != 2;
        unset($known_items['name' . $key_number], $known_items['more']);
        $wrong_count += count($known_items);
    }
}
echo $wrong_count, "\n";
