<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
t('enc', fn() => [urlencode("a b&c=d/é~*"), rawurlencode("a b&c=d/é~*"), urldecode("a+b%20c%2Fd%zz%4"), rawurldecode("a+b%20c"), base64_encode(""), base64_encode("a"), base64_encode("ab"), base64_encode("abc\xff"), base64_decode("YWJj/w=="), base64_decode("YW Jj\n"), base64_decode("YWJ"), base64_decode("Y"), base64_decode("YW*Jj", true), base64_decode("YWJj", true), base64_decode("YQ==", true), base64_decode("YQ=", true), base64_decode("YQ", true), base64_decode("YQ==YQ==", true), base64_decode("YQ===", true)]);
foreach (["http://user:pass@host:8080/p/a/t/h?query=1&b[]=2#frag", "//example.com/path", "/just/path?q", "mailto:a@b.c", "host:80", "a.com:80/x", "http://[::1]:80/", "file:///etc/passwd", "file:///c:/x", "http:///x", "http://h:999999/", ":80", "?q#f", "http://h?", "http://h#", "x:1", "http://a@b@c/", "foo://bar:/x", "http:/x", "", "#", "a b", "http://h:abc/"] as $u) { echo json_like($u), " => ", var_export(parse_url($u), true), "\n"; }
function json_like($s) { return var_export($s, true); }
t('pu', fn() => [parse_url("http://h:81/p", PHP_URL_PORT), parse_url("http://h/p", PHP_URL_QUERY), parse_url("http://h/p", PHP_URL_HOST)]);
t('pubad', fn() => parse_url("x", 9));
class Q { public $pub = 1; protected $prot = 2; private $priv = 3; public $n = null; }
enum Ub: string { case A = "a b"; }
t('hbq', fn() => [http_build_query(["a" => 1, "b" => [1, 2, "x" => ["y" => "z w"]], 5 => "five", "n" => null, "t" => true, "f" => false, "fl" => 0.1, "e" => Ub::A]), http_build_query([1, 2], "p_"), http_build_query(["a b" => "c d"], "", "&amp;", PHP_QUERY_RFC3986), http_build_query(new Q), http_build_query(["o" => new Q, "l" => [[1]]], "n")]);
t('ps', function() { parse_str("a=1&b[]=2&b[]=3&c[x][y]=4&d.e=5&f g=6&h[=7&i[a=8&j[ k]=9&=x&k&l[]&m=%20+&a=2", $r); return $r; });
t('ps2', function() { parse_str("arr[0]=a&arr[1]=b&arr[]=c&x[a][]=1&x[a][]=2&y[][z]=1", $r); return $r; });
t('hash', fn() => [md5(""), md5("abc"), sha1("abc"), crc32("The quick brown fox jumped over the lazy dog."), strlen(md5("x", true)), str_rot13("Hello"), sha1_file(__FILE__) === sha1(file_get_contents(__FILE__))]);
t('qp', fn() => [quoted_printable_encode("héllo=wörld \r\nline" . str_repeat("x", 80)), quoted_printable_decode("h=C3=A9llo=\r\nworld=3D=zz =\n")]);
