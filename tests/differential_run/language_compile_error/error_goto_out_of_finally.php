<?php
function f() {
    try {
        echo 1;
    } finally {
        goto after_try;
    }
    after_try:
}
