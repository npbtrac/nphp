<?php
// highlight_string(), highlight_file() and show_source(), as php-src's
// zend_highlight() colours the tokens.
$code_text = <<<'CODE'
<html><?php
// comment
/** doc */
namespace App\Sub;
use Foo\Bar as Baz;
#[Attr]
class Demo extends \Base implements namespace\Thing {
    const LIMIT = 0x1F + 1.5e3;
    public function run(int $count = 10): ?string {
        $text = "value {$count} and $count[1] \t tab";
        $heredoc = <<<EOT
        line $count
        EOT;
        echo __LINE__, __CLASS__, PHP_EOL, 'single & <b>';
        return $count > 2 ? null : `ls`;
    }
}
?>
tail <b>html</b>
<?= 1 + 2 ?>
CODE;
var_dump(highlight_string($code_text, true));
highlight_string('<?php echo 1;');
echo "\n";
var_dump(highlight_string("<?php \"unterminated", true));
var_dump(highlight_string('plain text only', true));
ini_set('highlight.keyword', '#123456');
var_dump(highlight_string('<?php if (true) {}', true));
var_dump(highlight_file(__DIR__ . '/missing_file.php', true));
var_dump(strlen(show_source(__FILE__, true)) > 100);
