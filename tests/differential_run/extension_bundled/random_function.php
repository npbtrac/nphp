<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
mt_srand(42); echo mt_rand(), " ", mt_rand(1, 100), " ", rand(), " ", rand(10, 1), " ", mt_rand(PHP_INT_MIN, PHP_INT_MAX), " ", mt_rand(0, 0xFFFFFFFFF), "\n";
mt_srand(42, MT_RAND_PHP); echo mt_rand(1,100), " ", mt_rand(), "\n";
$r = new Random\Randomizer(new Random\Engine\Mt19937(42)); echo $r->nextInt(), " ", $r->getInt(1, 6), " ", $r->nextFloat(), " ", $r->getFloat(0, 10), " ", bin2hex($r->getBytes(5)), " ", implode(",", $r->shuffleArray([1,2,3,4,5])), " ", $r->shuffleBytes("abcdef"), " ", implode(",", $r->pickArrayKeys(["a"=>1,"b"=>2,"c"=>3], 2)), " ", $r->getBytesFromString("abc", 6), "\n";
foreach ([Random\IntervalBoundary::ClosedClosed, Random\IntervalBoundary::OpenClosed, Random\IntervalBoundary::OpenOpen, Random\IntervalBoundary::ClosedOpen] as $b) echo $r->getFloat(-5.5, 3.25, $b), " ";
echo "\n";
$p = new Random\Engine\PcgOneseq128XslRr64(1); echo bin2hex($p->generate()), "\n"; $x = new Random\Engine\Xoshiro256StarStar(1); echo bin2hex($x->generate()), "\n"; $x->jump(); echo bin2hex($x->generate()), "\n"; $x->jumpLong(); echo bin2hex($x->generate()), "\n"; $p->jump(3); echo bin2hex($p->generate()), "\n";
$p2 = new Random\Engine\PcgOneseq128XslRr64("0123456789abcdef"); echo bin2hex($p2->generate()), " ";
$x2 = new Random\Engine\Xoshiro256StarStar(str_repeat("ab", 16)); echo bin2hex($x2->generate()), "\n";
$c = clone $p; echo bin2hex($c->generate()), " ", bin2hex($p->generate()), "\n";
$r2 = new Random\Randomizer(new Random\Engine\Xoshiro256StarStar(7)); echo $r2->getInt(-1000, 1000), " ", $r2->getInt(PHP_INT_MIN, PHP_INT_MAX), " ", $r2->nextInt(), " ", $r2->getFloat(1e-300, 1e-299), "\n";
mt_srand(3); $a = [1,2,3,4,5,6]; shuffle($a); echo implode(",", $a), " ", str_shuffle("abcdef"), " ", array_rand([1,2,3,4,5]), " ", implode(",", array_rand(["a"=>1,"b"=>2,"c"=>3,"d"=>4], 3)), "\n";
class MyEngine implements Random\Engine { private $i = 0; function generate(): string { return chr($this->i++); } }
$r3 = new Random\Randomizer(new MyEngine); echo $r3->getInt(0, 1000), " ", bin2hex($r3->getBytes(3)), "\n";
t('errors', fn() => [mt_rand(5, 1)]);
t('ri', fn() => random_int(5, 1));
t('rb', fn() => random_bytes(0));
t('rb2', fn() => [strlen(random_bytes(10)), random_int(3, 3), is_int(random_int(PHP_INT_MIN, PHP_INT_MAX)), mt_getrandmax(), getrandmax()]);
t('badseed', fn() => new Random\Engine\PcgOneseq128XslRr64("short"));
t('badmode', fn() => new Random\Engine\Mt19937(1, 5));
t('empty', fn() => (new Random\Randomizer(new class implements Random\Engine { function generate(): string { return ""; } }))->getInt(1, 2));
t('getfloat', fn() => (new Random\Randomizer)->getFloat(1, 1));
t('pick0', fn() => (new Random\Randomizer)->pickArrayKeys([], 1));
