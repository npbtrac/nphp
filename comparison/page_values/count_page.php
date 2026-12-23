<?php
// Run at the end of a request with `auto_append_file`: writes what the
// request holds to the file PAGE_VALUES names (count_page.c).
FFI::cdef('void count_page_values(const char *page_path);', getenv('PAGE_COUNTER'))
    ->count_page_values(getenv('PAGE_VALUES'));
