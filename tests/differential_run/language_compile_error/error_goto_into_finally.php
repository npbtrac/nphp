<?php
function f() {
    try {
        goto in_finally;
    } finally {
        in_finally:
        echo 1;
    }
}
