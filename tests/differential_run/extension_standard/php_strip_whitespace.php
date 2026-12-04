<?php
// php_strip_whitespace(): comments go, whitespace runs become one space,
// heredoc ends keep their line (Composer's classmap generator uses it).
$sourcePath = sys_get_temp_dir() . '/nphp_strip_whitespace_' . getmypid() . '.php';
file_put_contents($sourcePath, <<<'SOURCE'
<?php
/** A doc comment. */
namespace Sample\Space;

// A line comment.
class StripSample   {
    # A hash comment.
    public $textValue = <<<TEXT
    a heredoc $value
    TEXT;
    public $nowValue = <<<'RAW'
    a nowdoc
    RAW
    ;
    /* block */ function   runSample( $firstValue ,$secondValue )
    {
        return "x {$firstValue}"   .   'y';
    }
}
?>
trailing html
<?php echo 1;
SOURCE);
var_dump(php_strip_whitespace($sourcePath));
var_dump(php_strip_whitespace(__FILE__) === php_strip_whitespace(__FILE__));
unlink($sourcePath);
var_dump(@php_strip_whitespace($sourcePath));
