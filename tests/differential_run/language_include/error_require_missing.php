<?php
echo "before\n";
require 'does_not_exist.inc';
echo "never\n";
