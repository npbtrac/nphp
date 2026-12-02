<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), " ", $e->getCode(), "\n"; } }
t('ctype', fn() => [ctype_digit("123"), ctype_digit(""), ctype_digit(5), ctype_digit(48), ctype_digit(-1), ctype_digit(256), ctype_alpha(null), ctype_space(" \n"), ctype_print("a b"), ctype_graph("a b"), ctype_punct("!?"), ctype_xdigit("aF09"), ctype_cntrl("\t"), ctype_lower("ab"), ctype_upper("AB"), ctype_alnum("a1é"), ctype_digit(1.5)]);
foreach (["", "{", "[1,]", "\"\\ud800\"", "\"a\x01b\"", "\"\xff\"", "{\"\\u0000a\":1}", "[[1]]", "tru", "  1 2", "1", "[1]", "{\"a\":1}"] as $j) { var_dump(json_decode($j, false, 2)); echo json_last_error(), " ", json_last_error_msg(), "\n"; }
class P implements JsonSerializable { public $a = 1; protected $b = 2; function jsonSerialize(): mixed { return ["custom" => $this->a]; } }
class Q { public $x = [1, 2]; private $y = 3; public $n = null; }
enum S: string { case A = "a"; }
enum U { case A; }
t('enc', fn() => [json_encode(NAN), json_last_error_msg(), json_encode("\xff"), json_last_error_msg(), json_encode([1=>1, 2=>2]), json_encode([0=>1,1=>2]), json_encode(1.0), json_encode(1.0, JSON_PRESERVE_ZERO_FRACTION), json_encode(1e25), json_encode(0.1), json_encode(-0.0), json_encode("é/<>&\x27\"\u{2028}\x01😀"), json_encode("é/<>&\x27\"\u{2028}", JSON_UNESCAPED_UNICODE|JSON_UNESCAPED_SLASHES|JSON_HEX_TAG|JSON_HEX_AMP|JSON_HEX_APOS|JSON_HEX_QUOT), json_encode(["a"=>[1,[]],"b"=>new stdClass, "c" => [], "d" => ["x" => 1]], JSON_PRETTY_PRINT), json_encode(new P), json_encode(new Q), json_encode(S::A), json_encode([1, 2], JSON_FORCE_OBJECT), json_encode(["12", "1.5", "1e3", "x"], JSON_NUMERIC_CHECK), json_encode("bad\xff", JSON_INVALID_UTF8_SUBSTITUTE), json_encode("bad\xffx", JSON_INVALID_UTF8_IGNORE), json_encode([1, NAN], JSON_PARTIAL_OUTPUT_ON_ERROR), json_last_error()]);
t('unit', fn() => json_encode(U::A));
t('depth', fn() => [json_encode([[1]], 0, 1), json_last_error(), json_encode([[1]], 0, 2)]);
t('rec', function() { $a = new stdClass; $a->self = $a; return [json_encode($a), json_last_error(), json_encode($a, JSON_PARTIAL_OUTPUT_ON_ERROR)]; });
t('throw', fn() => json_decode("{", false, 512, JSON_THROW_ON_ERROR));
t('throwenc', fn() => json_encode(NAN, JSON_THROW_ON_ERROR));
t('dec', fn() => [json_decode("{\"0\":1,\"\":2,\"a\":{\"b\":[]}}"), json_decode("{\"0\":1}", true), json_decode(" [true , false,null] "), json_decode("\"\\u00e9\\ud83d\\ude00\\/\""), json_decode("1e400"), json_decode("123456789012345678901234567890", false, 512, JSON_BIGINT_AS_STRING), json_decode("12345678901234567890"), json_decode("{\"a\":1}", null, 512, JSON_OBJECT_AS_ARRAY), json_decode("-0"), json_decode("[1.0, -0.0, 1e2]"), json_decode("01"), json_decode("[1, 2"), json_decode("\"\xc3\xa9\""), json_decode("\"x\xff\"", false, 512, JSON_INVALID_UTF8_SUBSTITUTE), json_validate("[1]"), json_validate("[1"), json_last_error()]);
t('baddepth', fn() => json_decode("1", false, 0));
