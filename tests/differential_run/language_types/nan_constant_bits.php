<?php
// NAN is C's NAN, the positive quiet NaN; the NaN arithmetic makes (on
// x86, INF - INF) is the negative one. Both print as NAN.
var_dump(bin2hex(pack('E', NAN)));
var_dump(NAN, is_nan(NAN), NAN == NAN, is_nan(constant('NAN')));
