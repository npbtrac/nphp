<?php
// Arrays made, read, changed and counted, epic 18 (#128), story 2: one
// function a case, so that no case sees another's variables. Those that
// stop the script are in crates/nphp/tests/arrays_test.rs.
function run_case_1() {
    $item_list = [1,2,3]; echo $item_list[3];
}
run_case_1();
echo "\n";
function run_case_2() {
    $item_list = [1,2,3]; echo $item_list['x'];
}
run_case_2();
echo "\n";
function run_case_3() {
    $item_list = [1,2,3]; echo $item_list[null];
}
run_case_3();
echo "\n";
function run_case_4() {
    $item_list = ['' => 'e']; echo $item_list[null];
}
run_case_4();
echo "\n";
function run_case_5() {
    $item_list = [1,2,3]; echo $item_list[1.7];
}
run_case_5();
echo "\n";
function run_case_6() {
    $item_list = [1,2,3]; echo $item_list[true], $item_list[false];
}
run_case_6();
echo "\n";
function run_case_7() {
    $item_list = [1,2,3]; echo $item_list["1"], $item_list["01"];
}
run_case_7();
echo "\n";
function run_case_8() {
    $item_list = [1,2,3]; echo $item_list[$missing_one];
}
run_case_8();
echo "\n";
function run_case_9() {
    $item_list = [1,2,3]; echo $missing_one[1];
}
run_case_9();
echo "\n";
function run_case_10() {
    $item_list = [1,2,3]; echo $missing_one[$given_value];
}
run_case_10();
echo "\n";
function run_case_11() {
    $item_list = 5; echo $item_list[1];
}
run_case_11();
echo "\n";
function run_case_12() {
    $item_list = null; echo $item_list[1]; echo $item_list[1][2];
}
run_case_12();
echo "\n";
function run_case_13() {
    $item_list = true; echo $item_list['x'];
}
run_case_13();
echo "\n";
function run_case_14() {
    $item_list = 1.5; echo $item_list['x'];
}
run_case_14();
echo "\n";
function run_case_15() {
    $item_list = 'str'; echo isset($item_list[[]]) ? 1 : 0, empty($item_list[[]]) ? 1 : 0;
}
run_case_15();
echo "\n";
function run_case_16() {
    $item_list = 'str'; $item_list[0] = [1]; echo $item_list;
}
run_case_16();
echo "\n";
function run_case_17() {
    $item_list = ''; $item_list[3] = 'x'; echo $item_list;
}
run_case_17();
echo "\n";
function run_case_18() {
    $item_list = false; $item_list[] = 1; echo count($item_list);
}
run_case_18();
echo "\n";
function run_case_19() {
    $item_list = null; $item_list['k'] = 1; echo count($item_list);
}
run_case_19();
echo "\n";
function run_case_20() {
    $item_list = null; $item_list['k']['j'] = 1; echo count($item_list);
}
run_case_20();
echo "\n";
function run_case_21() {
    $item_list = ['x' => 'str']; $item_list['x'][1] = 'T'; echo $item_list['x'];
}
run_case_21();
echo "\n";
function run_case_22() {
    $item_list = ['x' => null]; $item_list['x']['y'] = 1; echo $item_list['x']['y'];
}
run_case_22();
echo "\n";
function run_case_23() {
    $item_list = ['x' => false]; $item_list['x']['y'] = 1; echo $item_list['x']['y'];
}
run_case_23();
echo "\n";
function run_case_24() {
    $item_list = [-5 => 1]; $item_list[] = 2; echo $item_list[-4];
}
run_case_24();
echo "\n";
function run_case_25() {
    $item_list = [5 => 'a', 3 => 'b']; $item_list[] = 'c'; echo $item_list[6];
}
run_case_25();
echo "\n";
function run_case_26() {
    $item_list = [1,2,3]; unset($item_list[2]); $item_list[] = 9; echo isset($item_list[2]) ? 'y' : 'n', $item_list[3];
}
run_case_26();
echo "\n";
function run_case_27() {
    $item_list = [1,2,3]; unset($item_list[9]); unset($item_list['x']); echo count($item_list);
}
run_case_27();
echo "\n";
function run_case_28() {
    unset($missing_one[1]); echo 'ok';
}
run_case_28();
echo "\n";
function run_case_29() {
    unset($missing_one[1][2]); echo 'ok';
}
run_case_29();
echo "\n";
function run_case_30() {
    $item_list = null; unset($item_list[1]); echo 'ok';
}
run_case_30();
echo "\n";
function run_case_31() {
    $item_list = false; unset($item_list[1]); echo 'ok';
}
run_case_31();
echo "\n";
function run_case_32() {
    $item_list = ['x' => ['y' => 1, 'z' => 2]]; unset($item_list['x']['y']); echo count($item_list['x']), count($item_list);
}
run_case_32();
echo "\n";
function run_case_33() {
    $item_list = ['x' => ['y' => 1]]; unset($item_list['q']['y']); echo count($item_list);
}
run_case_33();
echo "\n";
function run_case_34() {
    $item_list = [1]; unset($item_list[null]); unset($item_list[1.5]); echo count($item_list);
}
run_case_34();
echo "\n";
function run_case_35() {
    $item_list = ['n' => 1]; $item_list['n'] += 5; $item_list['n'] .= 'x'; echo $item_list['n'];
}
run_case_35();
echo "\n";
function run_case_36() {
    $item_list = ['n' => 1]; $item_list['m'] += 5; $item_list['p'] .= 'x'; echo $item_list['m'], $item_list['p'];
}
run_case_36();
echo "\n";
function run_case_37() {
    $item_list = ['n' => 1]; $item_list['m'] ??= 5; $item_list['n'] ??= 7; echo $item_list['m'], $item_list['n'];
}
run_case_37();
echo "\n";
function run_case_38() {
    $item_list = ['n' => 1]; echo $item_list['m']++; echo $item_list['m'];
}
run_case_38();
echo "\n";
function run_case_39() {
    $item_list = ['n' => 1]; echo ++$item_list['m']; echo $item_list['m'];
}
run_case_39();
echo "\n";
function run_case_40() {
    $item_list = ['n' => 1]; echo $item_list['m']--; echo $item_list['m'];
}
run_case_40();
echo "\n";
function run_case_41() {
    $item_list = ['n' => 1]; echo $item_list['n']--; echo --$item_list['n'];
}
run_case_41();
echo "\n";
function run_case_42() {
    $item_list = ['n' => 'a9']; $item_list['n']++; echo $item_list['n'];
}
run_case_42();
echo "\n";
function run_case_43() {
    $item_list = ['n' => [1]]; $item_list['n'] .= 'x'; echo $item_list['n'];
}
run_case_43();
echo "\n";
function run_case_44() {
    $item_list = ['n' => [1]]; $item_list['n'] += [5,6]; echo count($item_list['n']), $item_list['n'][1];
}
run_case_44();
echo "\n";
function run_case_45() {
    $item_list = ['n' => 6]; $item_list['n'] -= 2; $item_list['n'] *= 5; $item_list['n'] /= 4; echo $item_list['n']; $item_list['n'] %= 3; $item_list['n'] **= 3; echo $item_list['n'];
}
run_case_45();
echo "\n";
function run_case_46() {
    $item_list = ['n' => 6]; $item_list['n'] |= 1; $item_list['n'] &= 5; $item_list['n'] ^= 2; $item_list['n'] <<= 2; $item_list['n'] >>= 1; echo $item_list['n'];
}
run_case_46();
echo "\n";
function run_case_47() {
    $item_list[] += 5; echo $item_list[0];
}
run_case_47();
echo "\n";
function run_case_48() {
    $item_list[] .= 'x'; echo $item_list[0];
}
run_case_48();
echo "\n";
function run_case_49() {
    $item_list[]++; echo $item_list[0];
}
run_case_49();
echo "\n";
function run_case_50() {
    echo ($item_list = [1,2])[1];
}
run_case_50();
echo "\n";
function run_case_51() {
    echo [1,2,3][1];
}
run_case_51();
echo "\n";
function run_case_52() {
    echo ['a' => 'b']['a'];
}
run_case_52();
echo "\n";
function run_case_53() {
    echo [1,2,3][5];
}
run_case_53();
echo "\n";
function run_case_54() {
    echo "abc"[1];
}
run_case_54();
echo "\n";
function run_case_55() {
    echo "abc"[7];
}
run_case_55();
echo "\n";
function run_case_56() {
    $item_list = [[1,2],[3,4]]; echo $item_list[1][0], $item_list[0][1];
}
run_case_56();
echo "\n";
function run_case_57() {
    $item_list = [[1,2],[3,4]]; echo $item_list[5][0];
}
run_case_57();
echo "\n";
function run_case_58() {
    $item_list = [[1,2],[3,4]]; echo $item_list[5][0] ?? 'd';
}
run_case_58();
echo "\n";
function run_case_59() {
    $item_list = [[1,2],[3,4]]; echo $item_list[1][0][3];
}
run_case_59();
echo "\n";
function run_case_60() {
    $item_list = [[1,2],[3,4]]; echo isset($item_list[1][0][3]) ? 'y' : 'n', isset($item_list[1][0]) ? 'y' : 'n', isset($item_list[5][0]) ? 'y' : 'n';
}
run_case_60();
echo "\n";
function run_case_61() {
    $item_list = ['s' => 'str']; echo $item_list['s'][1], $item_list['s'][-1], isset($item_list['s'][9]) ? 'y' : 'n', isset($item_list['s'][1][0]) ? 'y' : 'n';
}
run_case_61();
echo "\n";
function run_case_62() {
    $item_list = ['s' => 'str']; echo $item_list['s'][9];
}
run_case_62();
echo "\n";
function run_case_63() {
    $item_list = [$missing_one, 'k' => $given_value, $missing_two => 1]; echo count($item_list);
}
run_case_63();
echo "\n";
function run_case_64() {
    $item_list = [1.5 => 1, null => 2, true => 3, '5' => 4]; echo count($item_list), $item_list[1], $item_list[5], $item_list[''];
}
run_case_64();
echo "\n";
function run_case_65() {
    $key_value = 'k'; $given_value = 'v'; $item_list = [$key_value => $given_value, "$key_value$key_value" => $given_value . $given_value, $given_value]; echo $item_list['kk'], $item_list[0], $item_list['k'];
}
run_case_65();
echo "\n";
function run_case_66() {
    $key_value = 1.5; $item_list = [$key_value => 1]; echo $item_list[1];
}
run_case_66();
echo "\n";
function run_case_67() {
    $key_value = null; $item_list = [$key_value => 1]; echo $item_list[''];
}
run_case_67();
echo "\n";
function run_case_68() {
    $quiet_value['m'] += 5; echo $quiet_value['m'];
}
run_case_68();
echo "\n";
function run_case_69() {
    $quiet_value['m']++; echo $quiet_value['m'];
}
run_case_69();
echo "\n";
function run_case_70() {
    $quiet_value['m']['n'] .= 'x'; echo $quiet_value['m']['n'];
}
run_case_70();
echo "\n";
function run_case_71() {
    $quiet_value['m']['n']--;
}
run_case_71();
echo "\n";
function run_case_72() {
    $quiet_value['m'][] .= 'x'; echo $quiet_value['m'][0];
}
run_case_72();
echo "\n";
function run_case_73() {
    $quiet_value[] [] .= 'x'; echo $quiet_value[0][0];
}
run_case_73();
echo "\n";
function run_case_74() {
    $quiet_value = null; $quiet_value['m'] += 5; echo $quiet_value['m'];
}
run_case_74();
echo "\n";
function run_case_75() {
    $quiet_value = null; $quiet_value[] += 5; echo $quiet_value[0];
}
run_case_75();
echo "\n";
function run_case_76() {
    $quiet_value = false; $quiet_value[] += 5; echo $quiet_value[0];
}
run_case_76();
echo "\n";
function run_case_77() {
    $quiet_value = false; $quiet_value['x']++; echo $quiet_value['x'];
}
run_case_77();
echo "\n";
function run_case_78() {
    $quiet_value['m'] ??= 5; echo $quiet_value['m'];
}
run_case_78();
echo "\n";
function run_case_79() {
    $quiet_value['m']['n'] ??= 5; echo $quiet_value['m']['n'];
}
run_case_79();
echo "\n";
function run_case_80() {
    $quiet_value = 'abc'; $quiet_value[1] ??= 'z'; echo $quiet_value;
}
run_case_80();
echo "\n";
function run_case_81() {
    $quiet_value = 'abc'; $quiet_value[5] ??= 'z'; echo $quiet_value;
}
run_case_81();
echo "\n";
function run_case_82() {
    $quiet_value['a'][$item_index]['c'] += $inner_index; echo 1;
}
run_case_82();
echo "\n";
function run_case_83() {
    $quiet_value[$item_index] = $inner_index;
}
run_case_83();
echo "\n";
function run_case_84() {
    $quiet_value[$item_index][$inner_index] = $key_value;
}
run_case_84();
echo "\n";
function run_case_85() {
    $quiet_value = [1,2]; $quiet_value[$item_index] .= $inner_index;
}
run_case_85();
echo "\n";
function run_case_86() {
    $quiet_value = [1,2]; $quiet_value['q'] = $quiet_value; $quiet_value['q'][0] = 'n'; echo count($quiet_value), $quiet_value[0], $quiet_value['q'][0], count($quiet_value['q']);
}
run_case_86();
echo "\n";
function run_case_87() {
    $quiet_value = [1,2]; $quiet_value[] = $quiet_value; $quiet_value[2][] = $quiet_value; echo count($quiet_value), count($quiet_value[2]), count($quiet_value[2][2]);
}
run_case_87();
echo "\n";
function run_case_88() {
    $item_index = 0; $quiet_value[$item_index++] = $item_index++; $quiet_value[$item_index++] = $item_index; echo $quiet_value[0], $quiet_value[2], $item_index;
}
run_case_88();
echo "\n";
function run_case_89() {
    $item_index = 0; $quiet_value[$item_index][$item_index++] = $item_index++; echo $quiet_value[0][0] ?? 'none', $quiet_value[1][0] ?? 'none', $item_index;
}
run_case_89();
echo "\n";
function run_case_90() {
    $item_index = 5; $quiet_value[$item_index] = ($item_index = 6); echo isset($quiet_value[5]) ? 5 : 6;
}
run_case_90();
echo "\n";
function run_case_91() {
    $quiet_value = ['a' => 1]; $first_value = $quiet_value['a'] = 7; echo $first_value, $quiet_value['a'];
}
run_case_91();
echo "\n";
function run_case_92() {
    $quiet_value = 'abc'; $first_value = $quiet_value[1] = 'zyx'; echo $first_value, $quiet_value;
}
run_case_92();
echo "\n";
function run_case_93() {
    $first_value = $quiet_value['a']['b'] = [1,2]; echo count($first_value);
}
run_case_93();
echo "\n";
function run_case_94() {
    $first_value = $quiet_value[] = 'last'; echo $first_value;
}
run_case_94();
echo "\n";
function run_case_95() {
    $first_value = ($quiet_value['m'] += 5); echo $first_value;
}
run_case_95();
echo "\n";
function run_case_96() {
    $first_value = ($quiet_value['m'] .= 5); echo $first_value;
}
run_case_96();
echo "\n";
function run_case_97() {
    if ($quiet_value['m'] = 5) echo 'yes';
}
run_case_97();
echo "\n";
function run_case_98() {
    if ($quiet_value['m'] ?? false) echo 'yes'; else echo 'no';
}
run_case_98();
echo "\n";
function run_case_99() {
    if ($quiet_value['m']) echo 'yes'; else echo 'no';
}
run_case_99();
echo "\n";
function run_case_100() {
    $quiet_value = [[]]; if ($quiet_value[0]) echo 'yes'; else echo 'no';
}
run_case_100();
echo "\n";
function run_case_101() {
    $quiet_value = [[1]]; if (!$quiet_value[0]) echo 'yes'; else echo 'no';
}
run_case_101();
echo "\n";
function run_case_102() {
    $quiet_value = [[1]]; echo $quiet_value[0] ? 'a' : 'b', $quiet_value[0] ?: 'c';
}
run_case_102();
echo "\n";
function run_case_103() {
    $quiet_value = [[1]]; while ($quiet_value[0]) { echo 'w'; $quiet_value[0] = []; }
}
run_case_103();
echo "\n";
function run_case_104() {
    $quiet_value = [[1]]; echo $quiet_value[0] && $quiet_value[0][0] ? 'a' : 'b', !$quiet_value ? 1 : 2, (bool)$quiet_value ? 1 : 2, $quiet_value xor [] ? 3 : 4;
}
run_case_104();
echo "\n";
function run_case_105() {
    echo (int)[], (int)[1], (float)[2], (string)[1];
}
run_case_105();
echo "\n";
function run_case_106() {
    echo (array)'x' === ['x'] ? 1 : 0;
}
run_case_106();
echo "\n";
function run_case_107() {
    $first_value = (array)$und; echo count($first_value);
}
run_case_107();
echo "\n";
function run_case_108() {
    $first_value = (array)[1,2]; echo count($first_value);
}
run_case_108();
echo "\n";
function run_case_109() {
    $first_value = (array)1.5; echo $first_value[0];
}
run_case_109();
echo "\n";
function run_case_110() {
    $first_value = (array)'text'; echo $first_value[0];
}
run_case_110();
echo "\n";
function run_case_111() {
    echo [1] . 'x';
}
run_case_111();
echo "\n";
function run_case_112() {
    echo 'a' . [1] . $und . 'b';
}
run_case_112();
echo "\n";
function run_case_113() {
    $item_list = [1]; echo 'a' . $item_list . 'b' . 'c' . $item_list;
}
run_case_113();
echo "\n";
function run_case_114() {
    $item_list = [1]; echo "x $item_list y";
}
run_case_114();
echo "\n";
function run_case_115() {
    $item_list = [1]; echo "x {$item_list[0]} y $item_list[0] z";
}
run_case_115();
echo "\n";
function run_case_116() {
    $item_list = ['k' => ['j' => 5]]; echo "x {$item_list['k']['j']} y $item_list[k] z";
}
run_case_116();
echo "\n";
function run_case_117() {
    $item_list = ['k' => 5]; echo "x $item_list[zz] {$item_list['yy']} z";
}
run_case_117();
echo "\n";
function run_case_118() {
    $item_list = [-1 => 'm', '-0' => 'z', '00' => 'zz']; echo "$item_list[-1] $item_list[-0] $item_list[00]";
}
run_case_118();
echo "\n";
function run_case_119() {
    $item_list = ['k' => 5]; $key_value = 'k'; echo "$item_list[$key_value] {$item_list[$key_value]} ${a}['k']";
}
run_case_119();
echo "\n";
function run_case_120() {
    $item_list = ['k' => 5]; echo "${a['k']}";
}
run_case_120();
echo "\n";
function run_case_121() {
    $item_list = [1]; echo [1] <=> [2], [1] == [1], [1] === [1], [1] != [2], [1,2] < [1,3], [1,2] > [3];
}
run_case_121();
echo "\n";
function run_case_122() {
    $item_list = [1]; echo $item_list == 1, $item_list == 'Array', $item_list == null, [] == null, [] == false, $item_list > 5, $item_list < 'zzz';
}
run_case_122();
echo "\n";
function run_case_123() {
    echo count([1,2], 1), count([[1,2],3], 1), count([[1,2],3], COUNT_RECURSIVE), COUNT_NORMAL;
}
run_case_123();
echo "\n";
function run_case_124() {
    echo call_user_func('count', [1,2,3]), call_user_func('sizeof', [1]);
}
run_case_124();
echo "\n";
function run_case_125() {
    $function_name = 'count'; echo $function_name([1,2]);
}
run_case_125();
echo "\n";
function run_case_126() {
    echo function_exists('count'), is_callable('sizeof');
}
run_case_126();
echo "\n";
function run_case_127() {
    $name = 'arr'; $$name = [1,2,3]; echo count($$name), $arr[1]; ${$name}[1] = 'x'; echo $arr[1]; $$name[] = 'y'; echo count($arr);
}
run_case_127();
echo "\n";
function run_case_128() {
    $name = 'arr'; $$name['k']['z'] = 1; echo $arr['k']['z']; unset($$name['k']['z']); echo count($arr['k']);
}
run_case_128();
echo "\n";
function run_case_129() {
    $name = 'arr'; echo isset($$name['k']) ? 1 : 0, $$name['k'] ?? 'd'; $$name['k'] .= 'x';
}
run_case_129();
echo "\n";
function run_case_130() {
    echo [1,2] == [2=>1] ? 1 : 0, [1,2] == ['1' => 2, '0' => 1] ? 1 : 0, [1,2] === [1=>2, 0=>1] ? 1 : 0, ['a'=>1,'b'=>2] == ['b'=>2,'a'=>1] ? 1 : 0;
}
run_case_130();
echo "\n";
function run_case_131() {
    echo [1,2,3] <=> [1,2], [1] <=> [2], ['a'=>1] <=> ['b'=>1], ['b'=>1] <=> ['a'=>1], [] <=> [1], [[1]] <=> [[2]], [1,'x'] <=> [1,'y'];
}
run_case_131();
echo "\n";
function run_case_132() {
    echo ['a'=>1] < ['b'=>1] ? 1 : 0, ['a'=>1] > ['b'=>1] ? 1 : 0, ['a'=>1] >= ['b'=>1] ? 1 : 0;
}
run_case_132();
echo "\n";
function run_case_133() {
    $item_list = [1,2]; $other_list = $item_list; $other_list[] = 3; $third_list = $other_list; unset($third_list[0]); echo count($item_list), count($other_list), count($third_list), $item_list == $other_list ? 1 : 0;
}
run_case_133();
echo "\n";
function run_case_134() {
    $item_list = [1,2]; $item_list = $item_list; $item_list[2] = $item_list; echo count($item_list[2]), count($item_list);
}
run_case_134();
echo "\n";
function run_case_135() {
    $item_list = ['x' => 1]; $other_list = $item_list + ['x' => 2, 'y' => 3]; echo $other_list['x'], $other_list['y'], count($item_list); $item_list += $other_list; echo count($item_list);
}
run_case_135();
echo "\n";
function run_case_136() {
    $item_list = [1]; $item_list += $item_list; echo count($item_list); $item_list += []; echo count($item_list); $last_value = [] + $item_list; echo count($last_value);
}
run_case_136();
echo "\n";
function run_case_137() {
    $item_list = []; $item_index = 0; while ($item_index < 1000) { $item_list[] = $item_index * 2; $item_index++; } echo count($item_list), $item_list[999]; $item_index = 0; $text_value = 0; while ($item_index < 1000) { $text_value += $item_list[$item_index]; ++$item_index; } echo $text_value;
}
run_case_137();
echo "\n";
function run_case_138() {
    $item_list = []; $item_index = 0; while ($item_index < 1000) { $item_list["k$item_index"] = $item_index; $item_index++; } echo count($item_list), $item_list['k999']; $item_index = 0; $text_value = 0; while ($item_index < 1000) { $text_value += $item_list['k' . $item_index]; if ($item_index % 3 == 0) unset($item_list["k$item_index"]); ++$item_index; } echo $text_value, count($item_list);
}
run_case_138();
echo "\n";
function run_case_139() {
    $item_list = []; $item_index = 1000; while ($item_index > 0) { $item_list[$item_index] = $item_index; $item_index -= 3; } echo count($item_list), $item_list[1], isset($item_list[2]) ? 1 : 0;
}
run_case_139();
echo "\n";
function run_case_140() {
    $item_list = []; $item_index = 0; while ($item_index < 300) { $item_list[$item_index % 7][$item_index % 11][] = $item_index; $item_index++; } echo count($item_list), count($item_list[3]), count($item_list[3][4]), $item_list[3][4][0], count($item_list, 1);
}
run_case_140();
echo "\n";
function run_case_141() {
    $item_list = []; $item_index = 0; while ($item_index < 20) { $item_list = [$item_list]; $item_index++; } echo count($item_list, 1);
}
run_case_141();
echo "\n";
function run_case_142() {
    $item_list = []; $item_index = 0; while ($item_index < 100000) { $item_list = [$item_list]; $item_index++; } echo 'deep'; $other_list = $item_list; unset($item_list); echo 'gone'; $other_list = 1; echo 'freed';
}
run_case_142();
echo "\n";
function run_case_143() {
    $item_list = [1,2,3]; $item_index = 0; while ($item_index < 3) { $item_list[$item_index]++; $item_list[$item_index] .= 'z'; echo $item_list[$item_index]; $item_index++; }
}
run_case_143();
echo "\n";
function run_case_144() {
    $item_list = ['n' => 0]; $item_index = 0; while ($item_index < 100) { $item_list['n'] += $item_index; $item_index++; } echo $item_list['n'];
}
run_case_144();
echo "\n";
function run_case_145() {
    @$item_list['x']; echo @$missing_one['x']['y'], @$other_list[1]; $item_list = [1]; echo @$item_list[4], 'q';
}
run_case_145();
echo "\n";
function run_case_146() {
    $item_list = [1,2]; echo $item_list ? 'T' : 'F', $item_list && true ? 'T' : 'F', $item_list || false ? 'T' : 'F', !$item_list ? 'T' : 'F'; if (!$item_list) echo 'no'; elseif ($item_list) echo 'yes';
}
run_case_146();
echo "\n";
function run_case_147() {
    $item_list = []; echo $item_list ? 'T' : 'F', $item_list && true ? 'T' : 'F', $item_list || false ? 'T' : 'F', !$item_list ? 'T' : 'F', empty($item_list) ? 'T' : 'F', isset($item_list) ? 'T' : 'F';
}
run_case_147();
echo "\n";
function run_case_148() {
    for ($item_index = 0, $item_list = [3, 2, 1]; $item_index < count($item_list); $item_index++) echo $item_list[$item_index];
}
run_case_148();
echo "\n";
function run_case_149() {
    $item_list = ['x' => 1, 'y' => 2]; switch ($item_list['x']) { case 1: echo 'one'; break; default: echo 'other'; } echo match($item_list['y']) { 2 => 'two', default => 'd' };
}
run_case_149();
echo "\n";
function run_case_150() {
    switch ([1,2]) { case [1,2]: echo 'eq'; break; case 1: echo 'n'; }
}
run_case_150();
echo "\n";
function run_case_151() {
    $item_list = [1]; print $item_list; print($item_list[0]);
}
run_case_151();
echo "\n";
function run_case_152() {
    echo is_callable([]) ? 1 : 0, is_callable(['a','b']) ? 1 : 0;
}
run_case_152();
echo "\n";
function run_case_153() {
    $item_list = ['k' => 'v']; eval('$item_list["n"] = [1,2]; echo count($item_list), $item_list["k"]; $loc = $item_list;'); echo count($loc), $item_list['n'][1]; $loc[] = 1; echo count($item_list);
}
run_case_153();
echo "\n";
function run_case_154() {
    $item_list = [1,2,3]; $other_list = [$item_list, $item_list]; $other_list[0][0] = 'm'; echo $item_list[0], $other_list[0][0], $other_list[1][0];
}
run_case_154();
echo "\n";
function run_case_155() {
    $item_list = ['a' => ['b' => ['c' => 1]]]; $total_count = $item_list['a']; $total_count['b']['c'] = 2; echo $item_list['a']['b']['c'], $total_count['b']['c']; $item_list['a']['b']['c']++; echo $item_list['a']['b']['c'];
}
run_case_155();
echo "\n";
function run_case_156() {
    $item_list[0] = 1; $item_list["0"] = 2; $item_list[0.9] = 3; $item_list[false] = 4; echo count($item_list), $item_list[0];
}
run_case_156();
echo "\n";
function run_case_157() {
    $item_list = [1e30 => 'x']; echo count($item_list);
}
run_case_157();
echo "\n";
function run_case_158() {
    $item_list = [NAN => 1, INF => 2]; echo count($item_list);
}
run_case_158();
echo "\n";
function run_case_159() {
    echo [1,2,3,][2], array(1,2,)[1], array()['x'] ?? 'none';
}
run_case_159();
echo "\n";
function run_case_160() {
    $first_value = [ 'a' => 1, 'b' => [ 'c' => 2, ], ]; echo $first_value['b']['c'];
}
run_case_160();
echo "\n";
function run_case_161() {
    $first_value = ["a" . "b" => 1 + 2, 3 * 4 => 'q']; echo $first_value['ab'], $first_value[12];
}
run_case_161();
echo "\n";
function run_case_162() {
    $item_index = 0; $first_value = [$item_index++, $item_index++, 'k' . $item_index => $item_index++]; echo $first_value[0], $first_value[1], $first_value['k2'], $item_index;
}
run_case_162();
echo "\n";
function run_case_163() {
    $item_index = 1; $first_value = [$item_index, $item_index = 5, $item_index]; echo $first_value[0], $first_value[1], $first_value[2];
}
run_case_163();
echo "\n";
function run_case_164() {
    $item_list = [3,1]; $item_list[0] = $item_list[1] + $item_list[0]; $item_list[1] = $item_list[0] . $item_list[1]; echo $item_list[0], $item_list[1];
}
run_case_164();
echo "\n";
function run_case_165() {
    $item_list = ['x' => 'abc']; $item_list['x'][1] = 'Z'; $text_value = $item_list['x']; $item_list['x'][0] = 'Y'; echo $text_value, $item_list['x'];
}
run_case_165();
echo "\n";
function run_case_166() {
    $item_list = 'abc'; $other_list = [$item_list]; $other_list[0][0] = 'X'; echo $item_list, $other_list[0];
}
run_case_166();
echo "\n";
function run_case_167() {
    $item_list = [1,2,3]; echo "{$item_list[0]}{$item_list[1]}$item_list[2]", "$item_list[0]-$item_list[1]", "{$item_list[0]}";
}
run_case_167();
echo "\n";
function run_case_168() {
    $item_list = ['b' => ['c' => 'd']]; echo "$item_list[b]";
}
run_case_168();
echo "\n";
function run_case_169() {
    echo "$missing_one[b] {$missing_one['c']} $missing_one[1]";
}
run_case_169();
echo "\n";
function run_case_170() {
    $item_list = [1]; $item_list[0] = [$item_list[0]]; $item_list[0][] = $item_list; echo count($item_list[0]), count($item_list[0][1]);
}
run_case_170();
echo "\n";
function run_case_171() {
    if (false) { $item_list = [[1] => $first_value]; } echo 1;
}
run_case_171();
echo "\n";
function run_case_172() {
    if (false) { $item_list = [$first_value, [1] => 2]; } echo 1;
}
run_case_172();
echo "\n";
function run_case_173() {
    if (false) { $item_list = [[$first_value] => 2]; } echo 1;
}
run_case_173();
echo "\n";
function run_case_174() {
    if (false) { $item_list = [[1,2] => 2, $first_value]; } echo 1;
}
run_case_174();
echo "\n";
function run_case_175() {
    if (false) { $item_list = [[1,2] => f()]; } echo 1;
}
run_case_175();
echo "\n";
function run_case_176() {
    if (false) { $item_list = [(1+2) => f(), [] => 1]; } echo 1;
}
run_case_176();
echo "\n";
function run_case_177() {
    if (false) { $item_list = [1 => 2][[]]; } echo 1;
}
run_case_177();
echo "\n";
function run_case_178() {
    if (false) { $item_list = -[]; } echo 1;
}
run_case_178();
echo "\n";
function run_case_179() {
    if (false) { $item_list = [] + 1; } echo 1;
}
run_case_179();
echo "\n";
function run_case_180() {
    if (false) { $item_list = [] . 'x'; } echo 1;
}
run_case_180();
echo "\n";
function run_case_181() {
    $missing_one[0] = $missing_one; echo count($missing_one), count($missing_one[0] ?? []);
}
run_case_181();
echo "\n";
function run_case_182() {
    $missing_one[] = $missing_one; echo count($missing_one), count($missing_one[0] ?? []);
}
run_case_182();
echo "\n";
function run_case_183() {
    $missing_one['x']['y'] = $missing_one; echo count($missing_one), count($missing_one['x']['y'] ?? []);
}
run_case_183();
echo "\n";
function run_case_184() {
    $missing_one[] .= $missing_one; echo count($missing_one), $missing_one[0];
}
run_case_184();
echo "\n";
function run_case_185() {
    $missing_one[] = [$missing_one]; echo count($missing_one), $missing_one[0];
}
run_case_185();
echo "\n";
function run_case_186() {
    $text_value = '1'; $text_value[$text_value] = 'x'; echo $text_value;
}
run_case_186();
echo "\n";
function run_case_187() {
    $text_value = '1'; $text_value[$text_value] = $text_value; echo $text_value;
}
run_case_187();
echo "\n";
function run_case_188() {
    $text_value = [[1]]; $text_value[0][$text_value[0][0]] = $text_value; echo count($text_value[0][1]);
}
run_case_188();
echo "\n";
function run_case_189() {
    unset($missing_one[$missing_one]); echo 1;
}
run_case_189();
echo "\n";
function run_case_190() {
    $missing_one[0] .= $missing_one; echo $missing_one[0];
}
run_case_190();
echo "\n";
function run_case_191() {
    $missing_one[0] += $missing_one; echo $missing_one[0];
}
run_case_191();
echo "\n";
function run_case_192() {
    $missing_one['k'] .= $missing_one; echo $missing_one['k'];
}
run_case_192();
echo "\n";
function run_case_193() {
    $missing_one['k']['l'] .= $missing_one; echo $missing_one['k']['l'];
}
run_case_193();
echo "\n";
function run_case_194() {
    unset($missing_one[$missing_one][1]); echo 1;
}
run_case_194();
echo "\n";
function run_case_195() {
    $missing_one = false; unset($missing_one[$missing_one][1]); echo 1;
}
run_case_195();
echo "\n";
function run_case_196() {
    isset($missing_one[$missing_one]); echo 1;
}
run_case_196();
echo "\n";
function run_case_197() {
    echo $missing_one[$missing_one];
}
run_case_197();
echo "\n";
function run_case_198() {
    echo $missing_one[$missing_one] ?? 5;
}
run_case_198();
echo "\n";
function run_case_199() {
    $first_value="5a"; echo 1.5 | $first_value;
}
run_case_199();
echo "\n";
function run_case_200() {
    $first_value="5a"; echo "1.5" | $first_value;
}
run_case_200();
echo "\n";
function run_case_201() {
    $first_value=1.5; echo "5a" | $first_value;
}
run_case_201();
echo "\n";
function run_case_202() {
    $first_value=1.5; echo "5a" & $first_value;
}
run_case_202();
echo "\n";
function run_case_203() {
    $first_value=1.5; echo "5a" ^ $first_value;
}
run_case_203();
echo "\n";
function run_case_204() {
    $first_value=1e30; echo "5a" ^ $first_value;
}
run_case_204();
echo "\n";
function run_case_205() {
    $first_value=1e30; echo 2.5 ^ $first_value;
}
run_case_205();
echo "\n";
function run_case_206() {
    echo 2.5 ^ $first_value;
}
run_case_206();
echo "\n";
function run_case_207() {
    $first_value=[1]; echo 5 . $first_value;
}
run_case_207();
echo "\n";
function run_case_208() {
    $first_value=[1]; echo "a" . $first_value;
}
run_case_208();
echo "\n";
function run_case_209() {
    $label_list=[1]; echo "a$missing_one{$label_list[9]}";
}
run_case_209();
echo "\n";
function run_case_210() {
    $label_list=[1]; echo "a$label_list{$label_list[9]}";
}
run_case_210();
echo "\n";
function run_case_211() {
    $label_list=[1]; echo $missing_one . $missing_one . $label_list[9];
}
run_case_211();
echo "\n";
function run_case_212() {
    $label_list=[1]; echo 'a' . $missing_one . $label_list[9];
}
run_case_212();
echo "\n";
function run_case_213() {
    $label_list=[1]; echo $missing_one . $label_list[9];
}
run_case_213();
echo "\n";
function run_case_214() {
    $label_list=[1]; echo $missing_one . 'b' . $label_list[9];
}
run_case_214();
echo "\n";
function run_case_215() {
    $label_list=[1]; echo 'a' . $missing_one . 'b' . $label_list[9] . $missing_one . $label_list[8];
}
run_case_215();
echo "\n";
function run_case_216() {
    $label_list=[1]; echo $missing_one . ($label_list[9] . $missing_one);
}
run_case_216();
echo "\n";
function run_case_217() {
    $label_list=[1]; $other_list = 'x'; $other_list .= $missing_one . $label_list[9];
}
run_case_217();
echo "\n";
function run_case_218() {
    $label_list=[1]; $other_list = 'x'; $other_list .= "a$missing_one{$label_list[9]}";
}
run_case_218();
echo "\n";
function run_case_219() {
    $label_list=[1]; echo "$missing_one$label_list[9]$missing_one$label_list[8]";
}
run_case_219();
echo "\n";
function run_case_220() {
    $label_list=[1]; $function_name='f'; echo "$missing_one$label_list[0]$label_list";
}
run_case_220();
echo "\n";
function run_case_221() {
    $label_list=[1]; echo "$label_list$missing_one$label_list[9]";
}
run_case_221();
echo "\n";
function run_case_222() {
    $label_list=[1]; echo "$missing_one[1]$missing_one{$label_list[7]}";
}
run_case_222();
echo "\n";
function run_case_223() {
    $label_list=[1]; echo "$label_list[0]{$label_list[7]}";
}
run_case_223();
echo "\n";
function run_case_224() {
    $label_list=[1]; echo "$label_list[0] $label_list {$label_list[7]}";
}
run_case_224();
echo "\n";
function run_case_225() {
    $label_list=[[1]]; echo "$label_list[0]{$label_list[7]}";
}
run_case_225();
echo "\n";
function run_case_226() {
    $label_list=[[1]]; echo "$label_list[0]$missing_one$label_list[7]";
}
run_case_226();
echo "\n";
function run_case_227() {
    $key_value='z'; echo "$missing_one{$$key_value}";
}
run_case_227();
echo "\n";
function run_case_228() {
    $key_value='z'; echo "$missing_one{${'q'}}$missing_one";
}
run_case_228();
echo "\n";
function run_case_229() {
    $key_value='z'; echo $missing_one . 'a' . $$key_value;
}
run_case_229();
echo "\n";
function run_case_230() {
    $item_list = 1; echo "$item_list{${$item_list = 'b'}}";
}
run_case_230();
echo "\n";
function run_case_231() {
    $item_list = 1; echo $item_list . 'c' . ($item_list = 2);
}
run_case_231();
echo "\n";
function run_case_232() {
    $item_list = 1; echo $item_list . ($item_list = 2);
}
run_case_232();
echo "\n";
function run_case_233() {
    $item_list = 1; echo $item_list . 'c' . $item_list++ . $item_list;
}
run_case_233();
echo "\n";
function run_case_234() {
    $item_list = 1; echo "$item_list" . 'c' . $item_list++ . "$item_list";
}
run_case_234();
echo "\n";
function run_case_235() {
    $label_list=[1]; echo "$missing_one{$label_list[9]}";
}
run_case_235();
echo "\n";
function run_case_236() {
    $label_list=[1]; echo "$label_list{$label_list[9]}";
}
run_case_236();
echo "\n";
function run_case_237() {
    $name_text=NAN; $label_list=[1]; echo "a$name_text{$label_list[9]}";
}
run_case_237();
echo "\n";
function run_case_238() {
    $name_text=NAN; $label_list=[1]; echo "$name_text{$label_list[9]} $label_list";
}
run_case_238();
echo "\n";
function run_case_239() {
    $name_text=null; $label_list=[1]; echo "[$name_text{$label_list[9]}]";
}
run_case_239();
echo "\n";
function run_case_240() {
    $name_text=true; $label_list=[1]; echo "[$name_text{$label_list[0]}]";
}
run_case_240();
echo "\n";
function run_case_241() {
    $name_text=1.5; $label_list=['x']; echo "[$name_text{$label_list[0]}] $name_text {$label_list[0]}";
}
run_case_241();
echo "\n";
function run_case_242() {
    $name_text='abc'; $label_list=['x']; echo "[$name_text{$label_list[0]}] $name_text {$label_list[0]}";
}
run_case_242();
echo "\n";
function run_case_243() {
    $name_text=''; $item_index = 0; $label_list=['x']; while ($item_index < 5) { $name_text = "$item_index $name_text {$label_list[0]}"; $item_index++; } echo $name_text;
}
run_case_243();
echo "\n";
function run_case_244() {
    $deep_list = ($deep_list[] = 5); echo $deep_list;
}
run_case_244();
echo "\n";
function run_case_245() {
    $deep_list = ($deep_list[] = $item_list); echo $deep_list;
}
run_case_245();
echo "\n";
function run_case_246() {
    $deep_list = ($deep_list[1][2] = 5); echo $deep_list;
}
run_case_246();
echo "\n";
function run_case_247() {
    $deep_list = $deep_list[1]++; echo $deep_list;
}
run_case_247();
echo "\n";
function run_case_248() {
    $deep_list = ++$deep_list[1]; echo $deep_list;
}
run_case_248();
echo "\n";
function run_case_249() {
    $deep_list = ($deep_list[1] ??= 7); echo $deep_list;
}
run_case_249();
echo "\n";
function run_case_250() {
    $deep_list = ($deep_list[1][2] ??= 7); echo $deep_list;
}
run_case_250();
echo "\n";
function run_case_251() {
    $deep_list = [3]; $deep_list = ($deep_list[0] ??= 7); echo $deep_list;
}
run_case_251();
echo "\n";
function run_case_252() {
    $key_value = 1; $key_value = ($deep_list[$key_value] = 7); echo $key_value, $deep_list[1];
}
run_case_252();
echo "\n";
function run_case_253() {
    $given_value = 'abc' . rand(1,1); $given_value = ($deep_list[0] = $given_value); echo $given_value, $deep_list[0];
}
run_case_253();
echo "\n";
function run_case_254() {
    $given_value = 'abc' . rand(1,1); $given_value = ($deep_list[$given_value] = $given_value); echo $given_value, $deep_list['abc1'];
}
run_case_254();
echo "\n";
function run_case_255() {
    $given_value = 'abc' . rand(1,1); $given_value = ($deep_list[$given_value][$given_value] = $given_value); echo $given_value, $deep_list['abc1']['abc1'];
}
run_case_255();
echo "\n";
function run_case_256() {
    $deep_list = 'abc'; $deep_list = ($deep_list[1] = 'x'); echo $deep_list;
}
run_case_256();
echo "\n";
function run_case_257() {
    $name_text = 'd'; $$name_text = ($deep_list[] = 5); echo $deep_list;
}
run_case_257();
echo "\n";
function run_case_258() {
    $name_text = 'd'; $deep_list = ($$name_text[] = 5); echo $deep_list;
}
run_case_258();
echo "\n";
function run_case_259() {
    $name_text = 'd'; $name_text = ($$name_text[] = 5); echo $name_text, $deep_list[0];
}
run_case_259();
echo "\n";
function run_case_260() {
    $item_index = 0; $item_list = []; while ($item_index < 3) { $item_list[$item_index] = $item_list; $item_index++; } echo count($item_list), count($item_list[2]);
}
run_case_260();
echo "\n";
function run_case_261() {
    $item_list = [1]; $other_list = 5; $other_list .= $item_list . $missing_one; echo $other_list;
}
run_case_261();
echo "\n";
function run_case_262() {
    $item_list = [1]; echo $item_list . $missing_one;
}
run_case_262();
echo "\n";
function run_case_263() {
    $item_list = [1]; echo $missing_one . $item_list;
}
run_case_263();
echo "\n";
function run_case_264() {
    $item_list = [1]; echo $item_list . 'x' . $missing_one;
}
run_case_264();
echo "\n";
function run_case_265() {
    $item_list = [1]; $missing_one .= $item_list; echo $missing_one;
}
run_case_265();
echo "\n";
function run_case_266() {
    $item_list = [1]; $other_list['x'] .= $item_list; echo $other_list['x'];
}
run_case_266();
echo "\n";
function run_case_267() {
    $item_list = [1]; $other_list['x'] .= $item_list . $item_list; echo $other_list['x'];
}
run_case_267();
echo "\n";
function run_case_268() {
    $item_list = [1]; $item_list .= $item_list; echo $item_list;
}
run_case_268();
echo "\n";
function run_case_269() {
    $item_list = [1]; $item_list .= $missing_one; echo $item_list;
}
run_case_269();
echo "\n";
function run_case_270() {
    $item_list = [1]; $item_list[0] .= $item_list; echo $item_list[0];
}
run_case_270();
echo "\n";
function run_case_271() {
    $item_list = [1]; echo $item_list, $missing_one;
}
run_case_271();
echo "\n";
function run_case_272() {
    $item_list = [1]; echo $item_list . $item_list;
}
run_case_272();
echo "\n";
function run_case_273() {
    $item_list = [1]; echo $item_list . $item_list . $item_list;
}
run_case_273();
echo "\n";
function run_case_274() {
    $quiet_value .= $quiet_value; echo $quiet_value;
}
run_case_274();
echo "\n";
function run_case_275() {
    $quiet_value = NAN; $quiet_value .= $quiet_value; echo $quiet_value;
}
run_case_275();
echo "\n";
function run_case_276() {
    $quiet_value = null; $quiet_value .= $quiet_value; echo $quiet_value;
}
run_case_276();
echo "\n";
function run_case_277() {
    $quiet_value = 5; $quiet_value .= $quiet_value; echo $quiet_value;
}
run_case_277();
echo "\n";
function run_case_278() {
    $quiet_value = [1]; $quiet_value .= $quiet_value . $quiet_value; echo $quiet_value;
}
run_case_278();
echo "\n";
function run_case_279() {
    $name_text='q'; $quiet_value = [1]; $$name_text .= $quiet_value; echo $quiet_value;
}
run_case_279();
echo "\n";
function run_case_280() {
    echo $missing_one . [1];
}
run_case_280();
echo "\n";
function run_case_281() {
    echo $missing_one . [$missing_one];
}
run_case_281();
echo "\n";
function run_case_282() {
    echo $missing_one . 'a' . [1] . $missing_one;
}
run_case_282();
echo "\n";
function run_case_283() {
    $missing_one .= [1]; echo $missing_one;
}
run_case_283();
echo "\n";
function run_case_284() {
    $missing_one .= [$missing_one]; echo $missing_one;
}
run_case_284();
echo "\n";
function run_case_285() {
    echo "a" . [1];
}
run_case_285();
echo "\n";
function run_case_286() {
    echo [1] . $missing_one;
}
run_case_286();
echo "\n";
function run_case_287() {
    $label_list[0] .= [1]; echo $label_list[0];
}
run_case_287();
echo "\n";
function run_case_288() {
    if (2 <=> empty($missing_one)) { echo 'y'; } else { echo 'n'; }
}
run_case_288();
echo "\n";
function run_case_289() {
    $total_count = true; if (2 <=> $total_count) { echo 'y'; } else { echo 'n'; }
}
run_case_289();
echo "\n";
function run_case_290() {
    $total_count = true; echo 2 <=> $total_count;
}
run_case_290();
echo "\n";
function run_case_291() {
    $total_count = true; if ((2 <=> $total_count)) { echo 'y'; } echo 'e';
}
run_case_291();
echo "\n";
function run_case_292() {
    $total_count = -1; echo false <=> $total_count;
}
run_case_292();
echo "\n";
function run_case_293() {
    $total_count = false; $key_value = -1; echo $total_count <=> $key_value;
}
run_case_293();
echo "\n";
function run_case_294() {
    $total_count = 'a'; echo false <=> (false <=> $total_count);
}
run_case_294();
echo "\n";
function run_case_295() {
    $total_count = 'a'; echo false <=> ((-4 ? false : 2) <=> $total_count);
}
run_case_295();
echo "\n";
function run_case_296() {
    $total_count = 5; echo true <=> $total_count;
}
run_case_296();
echo "\n";
function run_case_297() {
    $total_count = 0; echo true <=> $total_count;
}
run_case_297();
echo "\n";
function run_case_298() {
    $total_count = 5; echo $total_count <=> true;
}
run_case_298();
echo "\n";
function run_case_299() {
    $total_count = 5; echo $total_count <=> false;
}
run_case_299();
echo "\n";
function run_case_300() {
    $total_count = -5; echo $total_count <=> false;
}
run_case_300();
echo "\n";
function run_case_301() {
    $total_count = -5; echo $total_count < false ? 'y' : 'n';
}
run_case_301();
echo "\n";
function run_case_302() {
    $total_count = -5; echo $total_count > false ? 'y' : 'n';
}
run_case_302();
echo "\n";
function run_case_303() {
    $total_count = -5; echo false < $total_count ? 'y' : 'n';
}
run_case_303();
echo "\n";
function run_case_304() {
    $total_count = -5; if (false < $total_count) echo 'y'; else echo 'n';
}
run_case_304();
echo "\n";
function run_case_305() {
    $total_count = -5; if ($total_count > false) echo 'y'; else echo 'n';
}
run_case_305();
echo "\n";
function run_case_306() {
    $total_count = 2; if ($total_count > true) echo 'y'; else echo 'n';
}
run_case_306();
echo "\n";
function run_case_307() {
    $total_count = 2; if ($total_count == true) echo 'y'; else echo 'n';
}
run_case_307();
echo "\n";
function run_case_308() {
    $total_count = -5; echo null <=> $total_count;
}
run_case_308();
echo "\n";
function run_case_309() {
    $total_count = -5; echo $total_count <=> null;
}
run_case_309();
echo "\n";
function run_case_310() {
    $total_count = -5; echo $total_count < null ? 'y' : 'n';
}
run_case_310();
echo "\n";
function run_case_311() {
    $total_count = -5; $function_name = false; echo $function_name < $total_count ? 'y' : 'n';
}
run_case_311();
echo "\n";
function run_case_312() {
    $total_count = -5; $function_name = (1 > 2); echo $function_name <=> $total_count, $total_count <=> $function_name;
}
run_case_312();
echo "\n";
function run_case_313() {
    $total_count = -5.5; $function_name = (1 > 2); echo $function_name <=> $total_count, $total_count <=> $function_name;
}
run_case_313();
echo "\n";
function run_case_314() {
    $total_count = '-5'; $function_name = (1 > 2); echo $function_name <=> $total_count, $total_count <=> $function_name;
}
run_case_314();
echo "\n";
function run_case_315() {
    $total_count = -5; $function_name = null; echo $function_name <=> $total_count, $total_count <=> $function_name;
}
run_case_315();
echo "\n";
function run_case_316() {
    $total_count = 'a'; echo (false <=> $total_count) <=> false;
}
run_case_316();
echo "\n";
function run_case_317() {
    $total_count = 'a'; echo (false <=> $total_count) <=> true;
}
run_case_317();
echo "\n";
function run_case_318() {
    $total_count = 'a'; if ((false <=> $total_count) <=> true) echo 'y'; else echo 'n';
}
run_case_318();
echo "\n";
function run_case_319() {
    $total_count = 'a'; echo ($total_count <=> 'b') == true ? 'y' : 'n';
}
run_case_319();
echo "\n";
function run_case_320() {
    $total_count = 'a'; echo ($total_count <=> 'b') < false ? 'y' : 'n';
}
run_case_320();
echo "\n";
