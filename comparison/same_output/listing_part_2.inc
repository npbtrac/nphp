<?php
function declared_in_part() { return get_included_files()[0]; }
$GLOBALS["part_value"] = read_file_name(declared_in_part());
echo $part_value, "\n";
