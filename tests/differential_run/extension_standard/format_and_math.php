<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': '; var_dump($result); } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
foreach (["%.2f"=>[1.005,0.125,0.135,2.675,-0.125,1e20,123456789.987654321], "%e"=>[12.3456,0.00012,0,-1.5,1e100], "%.3e"=>[12.3456], "%g"=>[0.00001234,123456789,1e20,0.1,100000,1000000,1.5,0, -0.0001], "%G"=>[1e-10], "%.3g"=>[1234.5678], "%10.4f"=>[3.14159], "%-10s|"=>["ab"], "%05d"=>[-3], "%-05d|"=>[-3], "%+d"=>[5, -5], "%+.1f"=>[2.0], "%x"=>[-1], "%b"=>[5], "%o"=>[8], "%c"=>[65], "%u"=>[-1], "%'*10s"=>["x"], "%-'*5s|"=>["x"], "%5.1s|"=>["abc"], "%f"=>[1.5, INF, NAN, -INF], "%5.1e"=>[INF], "%d "=>[INF], "%s "=>[NAN], "%.0f"=>[2.5,3.5], "%.15f"=>[0.1], "%d"=>["12abc", 3.9, true, null], "%s"=>[1.5, true, null, 1e25]] as $f=>$vs) foreach ($vs as $v) echo $f, " ", var_export($v,true), " => [", sprintf($f, $v), "]\n";
t('pos', fn() => sprintf('%2$s %1$s %2$05d', "a", 7));
t('star', fn() => sprintf('%*d|%.*f', 5, 42, 2, 3.14159));
t('few', fn() => sprintf('%s %s', 1));
t('unknown', fn() => sprintf('%y', 1));
t('arg0', fn() => sprintf('%0$s', 1));
t('vs', fn() => vsprintf('%s-%s', [1, 2]));
t('vsfew', fn() => vsprintf('%s-%s', [1]));
t('pct', fn() => sprintf('100%% %s', 'x'));
t('arr', fn() => sprintf('%s', [1]));
t('prec', fn() => sprintf('%.60f', 1/3));
echo printf("%s=%d\n", "x", 5), "\n";
t('nf', fn() => [number_format(1.005, 2), number_format(1234567.891), number_format(1234.5678, 2, ",", "."), number_format(-0.4), number_format(0.5), number_format(1234.5, -2), number_format(-1234.567, 2), number_format(0, 3), number_format(1e15, 2), number_format(-0.0001, 2), number_format(12345, 2, '', ' ')]);
t('round', fn() => [round(1.005,2), round(2.5), round(-2.5), round(1.955,2), round(5.045,2), round(5.055,2), round(1234.5678, -2), round(3, 0), round(1234, -2), round(2.5, 0, PHP_ROUND_HALF_EVEN), round(-1.55, 1, PHP_ROUND_HALF_DOWN), round(1.5, 0, RoundingMode::TowardsZero), round(-1.2, 0, RoundingMode::NegativeInfinity), round(1.2, 0, RoundingMode::AwayFromZero), round(0.285, 2), round(1e20, 2)]);
t('roundbad', fn() => round(1.5, 0, 99));
t('floorceil', fn() => [floor(1.7), ceil(1.2), floor(-1.5), ceil(5), abs(-5), abs(-5.5), abs(PHP_INT_MIN)]);
t('minmax', fn() => [max(1, 2, "3"), max([1, 5, 3]), min("apple", "banana"), max([1, 2], [1, 3]), max("abc", 0), min([0, -0.0]), max(1, "1")]);
t('maxbad', fn() => max(5));
t('maxempty', fn() => max([]));
t('pow', fn() => [pow(2, 10), pow(2, -1), pow(2, 63), pow("3", 2), pow(-8, 1/3), 2 ** 0.5]);
t('intdiv', fn() => [intdiv(7, 2), intdiv(-7, 2)]);
t('intdiv0', fn() => intdiv(1, 0));
t('fn', fn() => [fmod(10, 3), fmod(-10, 3), fdiv(1, 0), sqrt(16), log(M_E), log(8, 2), log(100, 10), log10(1000), exp(1), sin(0), pi(), hypot(3, 4), deg2rad(180), is_nan(NAN), is_finite(INF), is_infinite(-INF), atan2(1, 1)]);
t('logbad', fn() => log(1, 0));
t('bases', fn() => [bindec("1101"), hexdec("ff"), hexdec("0xFF"), octdec("777"), decbin(5), dechex(255), decoct(8), dechex(-1), base_convert("ff", 16, 2), base_convert("zz", 36, 10), hexdec("ffffffffffffffffff"), bindec("102")]);
