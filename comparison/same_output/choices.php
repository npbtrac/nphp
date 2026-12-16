<?php
// Choosing (`? :`, `?:`, `??`) and the words `and`, `or` and `xor` (epic
// 17, story 4), in both modes as in PHP.
echo "-- choices\n";
function show_call($value_choices) { echo '(', $value_choices, ')'; return $value_choices; }
echo true ? show_call('a') : show_call('b'), false ? show_call('a') : show_call('b'), show_call(0) ?: show_call('c'), show_call('d') ?: show_call('e'), "\n";
echo null ?? show_call('f'), show_call('g') ?? show_call('h'), $missing_choices ?? show_call('i'), $missing_choices ?? $lost_choices ?? show_call('j'), "\n";
echo true ? false ? 1 : 2 : 3, (false ? 1 : 0) ? 2 : 3, false ? 1 : (true ? 2 : 3), 0 ?: '' ?: 'last', "\n";
$a_choices = 1; $b_choices = $a_choices ? $a_choices + 1 : $a_choices; $a_choices = $a_choices ?? 5; $c_choices = null; $c_choices = $c_choices ?? $a_choices; $d_choices = $c_choices ?: 9; $d_choices = $d_choices ?: 9; echo $a_choices, $b_choices, $c_choices, $d_choices, "\n";
$a_choices = $x_choices ?? $y_choices = 4; echo $a_choices, $y_choices; $e_choices = $a_choices == 4 ? $f_choices = 'yes' : $f_choices = 'no'; echo $e_choices, $f_choices; $g_choices = 'k' . 'l' ?? 'm'; echo $g_choices, 1 + 1 ? 'n' : 'o', !$a_choices ? 'p' : 'q', "\n";
echo "-- in-loops\n";
$odd_count_in_loops = 0; $last_text_in_loops = ''; $nothing_in_loops = null;
for ($i_in_loops = 0; $i_in_loops < 1000; ++$i_in_loops) { $odd_count_in_loops += $i_in_loops % 2 ? 1 : 0; $last_text_in_loops = $i_in_loops % 10 ?: $last_text_in_loops; $total_count_in_loops = ($total_count_in_loops ?? 0) + ($nothing_in_loops ?? $i_in_loops) + ($i_in_loops <=> 500); }
echo $odd_count_in_loops, ' ', $last_text_in_loops, ' ', $total_count_in_loops, ' '; $n_in_loops = 5; while ($n_in_loops ?: false) { echo $n_in_loops--; } $s_in_loops = 'text'; for ($i_in_loops = 0; $i_in_loops < 3; ++$i_in_loops) { $k_in_loops = $s_in_loops ?: 'none'; $k_in_loops .= $i_in_loops; $m_in_loops = $nothing_in_loops ?? $s_in_loops; $m_in_loops .= $i_in_loops; echo $k_in_loops, $m_in_loops; } echo $s_in_loops, "\n";
$limit_in_loops = 3; for ($i_in_loops = 0; $i_in_loops < $limit_in_loops; ++$i_in_loops) { echo $i_in_loops == $limit_in_loops - 1 ? 'end' : $i_in_loops; } $left_in_loops = 1.5; $right_in_loops = '1.5'; while ($left_in_loops == $right_in_loops) { ++$left_in_loops; } echo $left_in_loops, "\n";
echo "-- strange-values\n";
echo $u1_strange_values ? 1 : 2, $u2_strange_values ?: 3, NAN ? 4 : 5, NAN ?: 6, @$u3_strange_values ? 7 : 8, @$u4_strange_values ?: 9, $u5_strange_values . 'x' ?? 'y', "\n";
echo $u6_strange_values <=> $u7_strange_values, $u8_strange_values <> null ? 1 : 2, "\n"; $z_strange_values = $u9_strange_values ?? $u10_strange_values;
echo "-- words\n";
$a_words = true and false; $b_words = false or true; $c_words = true xor true; echo $a_words === true, $b_words === false, $c_words === true, ' ';
show_call(0) and show_call(1); show_call(1) or show_call(2); show_call(1) xor show_call(1); show_call(0) || show_call(0) AND show_call(5); echo "\n";
echo (1 and 'a') === true, (0 or '') === false, (1 xor 0) === true, ('a' xor 2.5) === false, (1 < 2 xor 2 < 1) === true, (true xor !1) === true, ' ';
if (1 or 0 and 0) { echo 'x'; } if ((1 xor 1) or 0) { echo 'no'; } if (1 xor 1 and 0) { echo 'y'; } if (0 Or 1 XoR 1) { echo 'no'; } elseif (1) { echo 'z'; } echo "\n";
$d_words = 0 or $d_words = 7; echo $d_words, 1 + 1 <=> 2 or 1, "\n"; $n_words = 0; while ($n_words < 5 and $n_words !== 3) { echo $n_words++; } echo "\n";
$u1_words and $u2_words; $u3_words or $u4_words; $u5_words xor $u6_words; NAN xor $u7_words;
echo "-- by-name\n";
function find_name($name_by_name) { echo '<', $name_by_name, '>'; return $name_by_name; }
$n_by_name = 'one_by_name'; echo $$n_by_name ?? 'none', ' '; $one_by_name = 5; echo $$n_by_name ?? 'none', $$n_by_name ?: 'zero', $$n_by_name ? 'yes' : 'no', $$n_by_name <=> 4, ' ', ${find_name('two_by_name')} ?? ${find_name('one_by_name')}, "\n";
echo $$lost_name_by_name ?? 'default', "\n";
echo "-- lines\n";
echo $u1_lines
 ??
 $u2_lines
 ;
echo $u3_lines
 ?
 1
 :
 $u4_lines
 ;
echo $u5_lines
 ?:
 $u6_lines
 ;
$a_lines = true
 ?
 $u7_lines
 : 2;
$u8_lines
 xor
 $u9_lines
 ;
$u10_lines
 and
 1;
echo $u11_lines
 <=>
 $u12_lines
 ;
echo NAN
 ? 1
 : 2;
