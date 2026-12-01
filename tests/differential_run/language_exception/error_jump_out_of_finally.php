<?php
echo "never\n";
while (true) {
    try { echo 1; } finally { break; }
}
