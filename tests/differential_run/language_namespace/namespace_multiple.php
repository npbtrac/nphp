<?php
namespace A;
function x() { return __FUNCTION__; }
namespace B;
function x() { return __FUNCTION__; }
echo x(), \A\x(), "\n";
echo Sub\thing();
