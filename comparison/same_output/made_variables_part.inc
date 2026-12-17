<?php
$given_value .= '-' . (isset($taken_value) ? $taken_value : 'none');
unset($taken_value);
$fresh_value = 'fresh';
return $given_value;
