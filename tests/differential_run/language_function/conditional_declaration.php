<?php
if (true) {
    function declared_inside()
    {
        return "inside if\n";
    }
}
echo declared_inside();
function make_nested()
{
    function nested_function()
    {
        return "nested\n";
    }
}
make_nested();
echo nested_function();
make_nested();
