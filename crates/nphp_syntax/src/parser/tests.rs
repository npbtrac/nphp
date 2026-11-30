//! Parser tests. Expressions are rendered as compact S-expressions, e.g.
//! `1 + 2 * 3` becomes `(+ 1 (* 2 3))`, which makes precedence visible.

use crate::ast::*;
use crate::parser::parse_with;
use crate::version::PhpVersion;

fn s(b: &Bytes) -> String {
    String::from_utf8_lossy(&b.0).into_owned()
}

fn member(m: &MemberName) -> String {
    match m {
        MemberName::Ident(i) => s(&i.name),
        MemberName::Expr(e) => format!("{{{}}}", sexp(e)),
    }
}

fn args(a: &Args) -> String {
    match a {
        Args::FirstClassCallable => "...".into(),
        Args::List(list) => list
            .iter()
            .map(|a| {
                let mut out = String::new();
                if let Some(name) = &a.name {
                    out.push_str(&format!("{}: ", s(&name.name)));
                }
                if a.spread {
                    out.push_str("...");
                }
                out.push_str(&sexp(&a.value));
                out
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn items(items: &[Option<ArrayItem>]) -> String {
    items
        .iter()
        .map(|item| match item {
            None => "_".into(),
            Some(item) => {
                let mut out = String::new();
                if item.spread {
                    out.push_str("...");
                }
                if let Some(key) = &item.key {
                    out.push_str(&format!("{} => ", sexp(key)));
                }
                if item.by_ref {
                    out.push('&');
                }
                out.push_str(&sexp(&item.value));
                out
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn binop(op: BinaryOp) -> &'static str {
    use BinaryOp::*;
    match op {
        Add => "+",
        Sub => "-",
        Mul => "*",
        Div => "/",
        Mod => "%",
        Pow => "**",
        Concat => ".",
        Shl => "<<",
        Shr => ">>",
        BitAnd => "&",
        BitOr => "|",
        BitXor => "^",
        And => "&&",
        Or => "||",
        LogicalAnd => "and",
        LogicalOr => "or",
        LogicalXor => "xor",
        Equal => "==",
        NotEqual => "!=",
        Identical => "===",
        NotIdentical => "!==",
        Less => "<",
        LessEqual => "<=",
        Greater => ">",
        GreaterEqual => ">=",
        Spaceship => "<=>",
        Coalesce => "??",
        Pipe => "|>",
    }
}

pub(crate) fn sexp(e: &Expr) -> String {
    use ExprKind::*;
    match &e.kind {
        Variable(name) => format!("${}", s(name)),
        VariableVariable(inner) => format!("${{{}}}", sexp(inner)),
        Name(n) => s(&n.text),
        Int(v) => v.to_string(),
        Float(v) => format!("{v:?}"),
        String(b) => format!("{:?}", s(b)),
        Interpolated(parts) | ShellExec(parts) => {
            let inner: Vec<_> = parts
                .iter()
                .map(|p| match p {
                    StringPart::Literal(b) => format!("{:?}", s(b)),
                    StringPart::Expr(e) => sexp(e),
                })
                .collect();
            let tag = if matches!(e.kind, ShellExec(_)) {
                "shell"
            } else {
                "interp"
            };
            format!("({tag} {})", inner.join(" "))
        }
        MagicConst(m) => format!("__{m:?}__").to_uppercase(),
        Array { items: list, .. } => format!("[{}]", items(list)),
        List(list) => format!("(list {})", items(list)),
        Unary { op, expr } => {
            let op = match op {
                UnaryOp::Not => "!",
                UnaryOp::Neg => "-",
                UnaryOp::Plus => "+",
                UnaryOp::BitNot => "~",
                UnaryOp::Silence => "@",
            };
            format!("({op} {})", sexp(expr))
        }
        Binary { op, lhs, rhs } => format!("({} {} {})", binop(*op), sexp(lhs), sexp(rhs)),
        Assign { target, value } => format!("(= {} {})", sexp(target), sexp(value)),
        AssignRef { target, value } => format!("(=& {} {})", sexp(target), sexp(value)),
        CompoundAssign { op, target, value } => {
            format!("({}= {} {})", binop(*op), sexp(target), sexp(value))
        }
        IncDec { op, expr } => format!("({op:?} {})", sexp(expr)),
        Ternary { cond, then, else_ } => match then {
            Some(then) => format!("(? {} {} {})", sexp(cond), sexp(then), sexp(else_)),
            None => format!("(?: {} {})", sexp(cond), sexp(else_)),
        },
        Cast { kind, expr } => format!("(({}) {})", format!("{kind:?}").to_lowercase(), sexp(expr)),
        InstanceOf { expr, class } => format!("(instanceof {} {})", sexp(expr), sexp(class)),
        Isset(list) => format!(
            "(isset {})",
            list.iter().map(sexp).collect::<Vec<_>>().join(" ")
        ),
        Empty(e) => format!("(empty {})", sexp(e)),
        Eval(e) => format!("(eval {})", sexp(e)),
        Include { kind, path } => {
            format!("({} {})", format!("{kind:?}").to_lowercase(), sexp(path))
        }
        Exit(arg) => match arg {
            Some(a) => format!("(exit {})", sexp(a)),
            None => "(exit)".into(),
        },
        Print(e) => format!("(print {})", sexp(e)),
        Clone { expr, with } => match with {
            Some(w) => format!("(clone {} {})", sexp(expr), sexp(w)),
            None => format!("(clone {})", sexp(expr)),
        },
        Throw(e) => format!("(throw {})", sexp(e)),
        Yield { key, value } => match (key, value) {
            (Some(k), Some(v)) => format!("(yield {} => {})", sexp(k), sexp(v)),
            (None, Some(v)) => format!("(yield {})", sexp(v)),
            _ => "(yield)".into(),
        },
        YieldFrom(e) => format!("(yield-from {})", sexp(e)),
        Call { callee, args: a } => {
            format!("(call {} {})", sexp(callee), args(a)).replace(" )", ")")
        }
        MethodCall {
            object,
            method,
            args: a,
            nullsafe,
        } => {
            let arrow = if *nullsafe { "?->" } else { "->" };
            format!(
                "({arrow}call {} {} {})",
                sexp(object),
                member(method),
                args(a)
            )
            .replace(" )", ")")
        }
        PropertyFetch {
            object,
            property,
            nullsafe,
        } => {
            let arrow = if *nullsafe { "?->" } else { "->" };
            format!("({arrow} {} {})", sexp(object), member(property))
        }
        StaticCall {
            class,
            method,
            args: a,
        } => format!("(::call {} {} {})", sexp(class), member(method), args(a)).replace(" )", ")"),
        StaticPropertyFetch { class, property } => {
            format!("(::$ {} {})", sexp(class), sexp(property))
        }
        ClassConstFetch { class, name } => format!("(:: {} {})", sexp(class), member(name)),
        ArrayDim { array, index } => match index {
            Some(i) => format!("(dim {} {})", sexp(array), sexp(i)),
            None => format!("(dim {})", sexp(array)),
        },
        New { class, args: a } => {
            let class = match class {
                NewClass::Expr(e) => sexp(e),
                NewClass::Anonymous(_) => "class{}".into(),
            };
            match a {
                Some(a) => format!("(new {class} {})", args(a)).replace(" )", ")"),
                None => format!("(new {class})"),
            }
        }
        Closure(c) => format!(
            "({}closure {} use({}))",
            if c.is_static { "static " } else { "" },
            c.params.len(),
            c.uses
                .iter()
                .map(|u| s(&u.name.name))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        ArrowFn(f) => format!("(fn {} => {})", f.params.len(), sexp(&f.body)),
        Match { subject, arms } => {
            let arms: Vec<_> = arms
                .iter()
                .map(|a| match &a.conds {
                    None => format!("default => {}", sexp(&a.body)),
                    Some(c) => format!(
                        "{} => {}",
                        c.iter().map(sexp).collect::<Vec<_>>().join(", "),
                        sexp(&a.body)
                    ),
                })
                .collect();
            format!("(match {} {})", sexp(subject), arms.join("; "))
        }
        Error => "ERROR".into(),
    }
}

/// Parses `<?php <code>;` and returns the single expression statement.
fn expr(code: &str) -> String {
    expr_v(code, PhpVersion::LATEST)
}

fn expr_v(code: &str, version: PhpVersion) -> String {
    let src = format!("<?php {code};");
    let result = parse_with(src.as_bytes(), version);
    assert!(
        result.errors.is_empty(),
        "errors in {code:?}: {:?}",
        result.errors
    );
    match &result.file.stmts[..] {
        [
            Stmt {
                kind: StmtKind::Expr(e),
                ..
            },
        ] => sexp(e),
        other => panic!("expected one expression statement, got {other:#?}"),
    }
}

fn errors(code: &str) -> Vec<String> {
    parse_with(code.as_bytes(), PhpVersion::LATEST)
        .errors
        .into_iter()
        .map(|e| e.message)
        .collect()
}

fn stmts(code: &str) -> Vec<Stmt> {
    let result = parse_with(code.as_bytes(), PhpVersion::LATEST);
    assert!(result.errors.is_empty(), "errors: {:?}", result.errors);
    result.file.stmts
}

// ---------------------------------------------------------------------------
// Precedence and associativity
// ---------------------------------------------------------------------------

#[test]
fn arithmetic_precedence() {
    assert_eq!(expr("1 + 2 * 3"), "(+ 1 (* 2 3))");
    assert_eq!(expr("1 - 2 - 3"), "(- (- 1 2) 3)");
    assert_eq!(expr("2 ** 3 ** 2"), "(** 2 (** 3 2))");
    assert_eq!(expr("-2 ** 2"), "(- (** 2 2))");
    assert_eq!(
        expr("1 + 2 . 'x'"),
        "(. (+ 1 2) \"x\")",
        "PHP 8: + binds tighter than ."
    );
    assert_eq!(expr("'a' . 1 << 2"), "(. \"a\" (<< 1 2))");
    assert_eq!(expr("$a % 2 * 3"), "(* (% $a 2) 3)");
}

#[test]
fn logical_precedence() {
    assert_eq!(expr("$a || $b && $c"), "(|| $a (&& $b $c))");
    assert_eq!(expr("$a or $b and $c"), "(or $a (and $b $c))");
    assert_eq!(expr("$a xor $b or $c"), "(or (xor $a $b) $c)");
    assert_eq!(expr("$a | $b ^ $c & $d"), "(| $a (^ $b (& $c $d)))");
    assert_eq!(expr("$a == $b && $c < $d"), "(&& (== $a $b) (< $c $d))");
    assert_eq!(expr("$a ?? $b ?? $c"), "(?? $a (?? $b $c))");
    assert_eq!(expr("$a ?? $b || $c"), "(?? $a (|| $b $c))");
}

#[test]
fn assignment_binds_to_the_variable_on_its_left() {
    assert_eq!(expr("$a = $b = 3"), "(= $a (= $b 3))");
    assert_eq!(expr("$a = $b or $c"), "(or (= $a $b) $c)");
    assert_eq!(expr("$a = $b || $c"), "(= $a (|| $b $c))");
    assert_eq!(expr("!$a = f()"), "(! (= $a (call f)))");
    assert_eq!(expr("$x && $y = 5"), "(&& $x (= $y 5))");
    assert_eq!(expr("$a += $b ??= 1"), "(+= $a (??= $b 1))");
    assert_eq!(expr("$a = &$b"), "(=& $a $b)");
    assert_eq!(expr("[$a, [, $b]] = $c"), "(= [$a [_ $b]] $c)");
    assert_eq!(expr("list('k' => $v) = $c"), "(= (list \"k\" => $v) $c)");
}

#[test]
fn unary_operators() {
    assert_eq!(expr("!$a instanceof B"), "(! (instanceof $a B))");
    assert_eq!(expr("!$a && $b"), "(&& (! $a) $b)");
    assert_eq!(expr("-$a * 2"), "(* (- $a) 2)");
    assert_eq!(expr("(int) $a + 1"), "(+ ((int) $a) 1)");
    assert_eq!(expr("@$a[0] ?? 1"), "(?? (@ (dim $a 0)) 1)");
    assert_eq!(expr("++$a[0]"), "(PreInc (dim $a 0))");
    assert_eq!(expr("$a++ + 1"), "(+ (PostInc $a) 1)");
    assert_eq!(expr("print $a and $b"), "(and (print $a) $b)");
}

#[test]
fn ternary() {
    assert_eq!(expr("$a ? $b : $c"), "(? $a $b $c)");
    assert_eq!(expr("$a ?: $c"), "(?: $a $c)");
    assert_eq!(expr("$a ? 1 : ($b ? 2 : 3)"), "(? $a 1 (? $b 2 3))");
    assert_eq!(expr("($a ? 1 : 2) ? 3 : 4"), "(? (? $a 1 2) 3 4)");
    assert_eq!(
        expr("$a ?: $b ?: $c"),
        "(?: (?: $a $b) $c)",
        "chained short ternary is allowed"
    );
    assert_eq!(expr("$a = $b ? 1 : 2"), "(= $a (? $b 1 2))");
    assert!(
        errors("<?php $a ? 1 : $b ? 2 : 3;")
            .iter()
            .any(|e| e.contains("nested ternary"))
    );
}

#[test]
fn comparisons_cannot_be_chained() {
    assert!(
        errors("<?php 1 < 2 < 3;")
            .iter()
            .any(|e| e.contains("cannot be chained"))
    );
    assert!(
        errors("<?php $a == $b == $c;")
            .iter()
            .any(|e| e.contains("cannot be chained"))
    );
    assert_eq!(expr("$a == $b < $c"), "(== $a (< $b $c))");
}

#[test]
fn pipe_operator() {
    assert_eq!(
        expr("$x |> trim(...) |> strlen(...)"),
        "(|> (|> $x (call trim ...)) (call strlen ...))"
    );
    assert_eq!(expr("$a . $b |> f(...)"), "(|> (. $a $b) (call f ...))");
    assert_eq!(expr("$x |> f(...) == 3"), "(== (|> $x (call f ...)) 3)");
    // PHP 8.4 has no pipe operator.
    let result = parse_with(b"<?php $x |> f(...);", PhpVersion::Php84);
    assert!(!result.errors.is_empty());
}

#[test]
fn include_and_throw_take_everything_to_their_right() {
    assert_eq!(expr("include 'a' . 'b'"), "(include (. \"a\" \"b\"))");
    assert_eq!(
        expr("require_once __DIR__ . '/x.php'"),
        "(requireonce (. __DIR__ \"/x.php\"))"
    );
    assert_eq!(expr("$a ?? throw new E()"), "(?? $a (throw (new E)))");
}

// ---------------------------------------------------------------------------
// Postfix chains, calls and `new`
// ---------------------------------------------------------------------------

#[test]
fn member_access_chains() {
    assert_eq!(expr("$a->b->c()"), "(->call (-> $a b) c)");
    assert_eq!(expr("$a?->b()?->c"), "(?-> (?->call $a b) c)");
    assert_eq!(expr("$a->$b"), "(-> $a {$b})");
    assert_eq!(expr("$a->{'b' . 'c'}()"), "(->call $a {(. \"b\" \"c\")})");
    assert_eq!(expr("$a->list"), "(-> $a list)");
    assert_eq!(expr("$a[0][] = 1"), "(= (dim (dim $a 0)) 1)");
    assert_eq!(expr("$$a['b']"), "(dim ${$a} \"b\")");
    assert_eq!(expr("${'a' . 'b'}"), "${(. \"a\" \"b\")}");
}

#[test]
fn static_access() {
    assert_eq!(expr("Foo::bar()"), "(::call Foo bar)");
    assert_eq!(expr("Foo::BAR"), "(:: Foo BAR)");
    assert_eq!(expr("Foo::class"), "(:: Foo class)");
    assert_eq!(expr("Foo::$bar"), "(::$ Foo $bar)");
    assert_eq!(expr("Foo::$bar()"), "(::call Foo {$bar})");
    assert_eq!(expr("static::new()"), "(::call static new)");
    assert_eq!(expr("$obj::CONSTANT"), "(:: $obj CONSTANT)");
    assert_eq!(expr("Foo::{$name}"), "(:: Foo {$name})");
    assert_eq!(expr("\\App\\Foo::list()"), "(::call \\App\\Foo list)");
}

#[test]
fn calls_and_arguments() {
    assert_eq!(expr("f(1, ...$rest)"), "(call f 1, ...$rest)");
    assert_eq!(expr("f(name: 1, array: 2)"), "(call f name: 1, array: 2)");
    assert_eq!(expr("strlen(...)"), "(call strlen ...)");
    assert_eq!(expr("$obj->method(...)"), "(->call $obj method ...)");
    assert_eq!(expr("f(1,)"), "(call f 1)");
    assert_eq!(expr("'strlen'('x')"), "(call \"strlen\" \"x\")");
    assert_eq!(expr("(function () {})()"), "(call (closure 0 use()))");
    assert_eq!(expr("namespace\\f()"), "(call namespace\\f)");
}

#[test]
fn new_expressions() {
    assert_eq!(expr("new Foo"), "(new Foo)");
    assert_eq!(expr("new Foo(1)"), "(new Foo 1)");
    assert_eq!(
        expr("new Foo()->bar()"),
        "(->call (new Foo) bar)",
        "PHP 8.4"
    );
    assert_eq!(expr("new $cls->name"), "(new (-> $cls name))");
    // Found in Laravel.
    assert_eq!(
        expr("new static::$builder($q)"),
        "(new (::$ static $builder) $q)"
    );
    assert_eq!(
        expr("new static::$classes[static::class]($m)"),
        "(new (dim (::$ static $classes) (:: static class)) $m)"
    );
    assert_eq!(expr("new Foo::$a->b"), "(new (-> (::$ Foo $a) b))");
    assert_eq!(expr("new static"), "(new static)");
    assert_eq!(expr("new (trim(' A '))"), "(new (call trim \" A \"))");
    assert_eq!(expr("new class(1) { }"), "(new class{} 1)");
    assert_eq!(expr("new readonly class { }"), "(new class{})");
}

#[test]
fn clone() {
    assert_eq!(expr("clone $a->b"), "(clone (-> $a b))");
    assert_eq!(expr("clone($a)"), "(clone $a)");
    // Parentheses belong to the operand unless they form an argument list
    // (php-src lazy_objects/gh20905, indirect_method_call_004).
    assert_eq!(expr("clone (new A)->z"), "(clone (-> (new A) z))");
    assert_eq!(expr("clone($a)->foo()"), "(clone (->call $a foo))");
    assert_eq!(
        expr_v("clone (new A)->z", PhpVersion::Php84),
        "(clone (-> (new A) z))"
    );
    assert_eq!(expr("clone($a,)"), "(clone $a)");
    assert_eq!(
        expr("clone($a, ['x' => 1])"),
        "(clone $a [\"x\" => 1])",
        "PHP 8.5"
    );
    let result = parse_with(b"<?php clone($a, ['x' => 1]);", PhpVersion::Php84);
    assert!(result.errors.iter().any(|e| e.message.contains("PHP 8.5")));
}

#[test]
fn closures_and_arrow_functions() {
    assert_eq!(
        expr("function ($a) use ($b, &$c) { return 1; }"),
        "(closure 1 use(b c))"
    );
    assert_eq!(expr("static fn($x) => $x * 2"), "(fn 1 => (* $x 2))");
    assert_eq!(expr("fn() => $a or $b"), "(fn 0 => (or $a $b))");
    assert_eq!(expr("#[Pure] fn(int ...$x): int => 1"), "(fn 1 => 1)");
    assert_eq!(
        expr("array_map(fn($x) => $x + 1, $list)"),
        "(call array_map (fn 1 => (+ $x 1)), $list)"
    );
}

#[test]
fn match_expression() {
    assert_eq!(
        expr("match ($x) { 1, 2 => 'a', default => 'b', }"),
        "(match $x 1, 2 => \"a\"; default => \"b\")"
    );
}

#[test]
fn yield_expressions() {
    assert_eq!(expr("yield"), "(yield)");
    assert_eq!(expr("yield $v"), "(yield $v)");
    assert_eq!(expr("yield $k => $v"), "(yield $k => $v)");
    assert_eq!(expr("$x = yield $v"), "(= $x (yield $v))");
    assert_eq!(expr("yield from gen()"), "(yield-from (call gen))");
    // php-src generators/yield_unary_precedence
    assert_eq!(expr("yield * -1"), "(* (yield) (- 1))");
    assert_eq!(expr("yield -1"), "(yield (- 1))");
    assert_eq!(expr("f(yield)"), "(call f (yield))");
}

#[test]
fn keyword_expressions() {
    assert_eq!(expr("isset($a, $b[0])"), "(isset $a (dim $b 0))");
    assert_eq!(expr("empty($a)"), "(empty $a)");
    assert_eq!(expr("exit"), "(exit)");
    assert_eq!(expr("die('x')"), "(exit \"x\")");
    // PHP 8.4: exit() is a function.
    assert_eq!(expr("exit(...)"), "(call exit ...)");
    assert_eq!(expr("exit(status: 1)"), "(call exit status: 1)");
    assert_eq!(expr("readonly()"), "(call readonly)");
    // PHP 8.5: clone() is a function.
    assert_eq!(expr("clone(...)"), "(call clone ...)");
    assert_eq!(expr("clone(object: $a)"), "(call clone object: $a)");
    assert_eq!(expr("array(1, 'a' => &$b)"), "[1 \"a\" => &$b]");
    assert_eq!(expr("[...$a, ...$b]"), "[...$a ...$b]");
    assert_eq!(expr("__LINE__ + __CLASS__"), "(+ __LINE__ __CLASS__)");
    assert_eq!(expr("(void) f()"), "((void) (call f))");
}

// ---------------------------------------------------------------------------
// Literals and strings
// ---------------------------------------------------------------------------

#[test]
fn number_literals() {
    assert_eq!(
        expr("0x1F + 0b11 + 0o7 + 017 + 1_000"),
        "(+ (+ (+ (+ 31 3) 7) 15) 1000)"
    );
    assert_eq!(expr("9223372036854775808"), "9.223372036854776e18");
    assert_eq!(expr("1.5e3"), "1500.0");
}

#[test]
fn string_escapes() {
    assert_eq!(expr(r"'a\'b\\c\n'"), r#""a'b\\c\\n""#);
    assert_eq!(expr(r#""\t\x41\101\u{1F418}\$x\q""#), "\"\\tAA🐘$x\\\\q\"");
    assert_eq!(
        expr(r#""\{$x}""#),
        r#"(interp "\\{" $x "}")"#,
        "backslash-brace does not start the brace syntax"
    );
}

#[test]
fn simple_interpolation() {
    assert_eq!(expr(r#""Hi $name!""#), r#"(interp "Hi " $name "!")"#);
    assert_eq!(
        expr(r#""$a[key] $a[0] $a[-1] $a[$i] $a[01]""#),
        r#"(interp (dim $a "key") " " (dim $a 0) " " (dim $a -1) " " (dim $a $i) " " (dim $a "01"))"#
    );
    assert_eq!(
        expr(r#""$obj->name->x""#),
        r#"(interp (-> $obj name) "->x")"#
    );
    // php-src numeric_strings/neg_num_string
    assert_eq!(
        expr(r#""$a[-0] $a[0x0] $a[1_0] $a[9223372036854775808]""#),
        r#"(interp (dim $a "-0") " " (dim $a "0x0") " " (dim $a "1_0") " " (dim $a "9223372036854775808"))"#
    );
    assert_eq!(
        expr(r#"b"bin $x" . b'raw'"#),
        r#"(. (interp "bin " $x) "raw")"#
    );
    assert_eq!(expr(r#""$obj?->name""#), r#"(interp (?-> $obj name))"#);
    assert_eq!(expr(r#""cost: $""#), r#""cost: $""#);
}

#[test]
fn complex_interpolation() {
    assert_eq!(
        expr(r#""{$a['b']["c"]}""#),
        r#"(interp (dim (dim $a "b") "c"))"#
    );
    assert_eq!(
        expr(r#""{$obj->get(1)} done""#),
        r#"(interp (->call $obj get 1) " done")"#
    );
    assert_eq!(
        expr(r#""${name} ${arr['k']} ${'x' . $y}""#),
        r#"(interp $name " " (dim $arr "k") " " ${(. "x" $y)})"#
    );
    assert_eq!(expr("`ls $dir`"), r#"(shell "ls " $dir)"#);
    // A keyword is still a variable name inside ${...} (php-src expect_020).
    assert_eq!(
        expr(r#""${var} ${var[1]}""#),
        r#"(interp $var " " (dim $var 1))"#
    );
}

#[test]
fn heredoc_removes_closing_indentation() {
    let code = "<<<EOT\n    <p>\n      $name\n    </p>\n    EOT";
    assert_eq!(expr(code), r#"(interp "<p>\n  " $name "\n</p>")"#);
    assert_eq!(expr("<<<'RAW'\n  a $b\n   c\n  RAW"), r#""a $b\n c""#);
    assert_eq!(expr("<<<EOT\nEOT"), r#""""#);
    assert_eq!(
        expr("<<<EOT\n\\\"q\\\" {$a}\nEOT"),
        r#"(interp "\\\"q\\\" " $a)"#
    );
    assert!(
        errors("<?php <<<EOT\n  a\n    EOT;")
            .iter()
            .any(|e| e.contains("indentation"))
    );
}

// ---------------------------------------------------------------------------
// Statements and declarations
// ---------------------------------------------------------------------------

#[test]
fn alternative_syntax_and_templates() {
    let parsed =
        stmts("<ul><?php foreach ($xs as $k => &$x): ?><li><?= $x ?></li><?php endforeach ?></ul>");
    assert!(matches!(parsed[0].kind, StmtKind::InlineHtml(_)));
    let StmtKind::Foreach {
        key, by_ref, body, ..
    } = &parsed[1].kind
    else {
        panic!()
    };
    assert!(key.is_some() && *by_ref);
    assert!(matches!(body[0].kind, StmtKind::InlineHtml(_)));
    assert!(matches!(body[1].kind, StmtKind::Echo(_)));
    assert!(matches!(parsed[2].kind, StmtKind::InlineHtml(_)));
}

#[test]
fn if_elseif_else() {
    let parsed = stmts("<?php if ($a) f(); elseif ($b) { g(); } else if ($c) h(); else i();");
    let StmtKind::If { elseifs, else_, .. } = &parsed[0].kind else {
        panic!()
    };
    assert_eq!(elseifs.len(), 1);
    // `else if` is an `else` containing an `if`.
    assert!(matches!(
        else_.as_deref(),
        Some([Stmt {
            kind: StmtKind::If { .. },
            ..
        }])
    ));
}

#[test]
fn namespaces_and_use() {
    let parsed = stmts(
        "<?php namespace App\\Http; use Foo\\{Bar, Baz as Q, function helper}; use const A\\B; use \\X as Y;",
    );
    let StmtKind::Use { items, .. } = &parsed[1].kind else {
        panic!()
    };
    let names: Vec<_> = items.iter().map(|i| (s(&i.name.text), i.kind)).collect();
    assert_eq!(
        names,
        vec![
            ("Foo\\Bar".into(), UseKind::Normal),
            ("Foo\\Baz".into(), UseKind::Normal),
            ("Foo\\helper".into(), UseKind::Function),
        ]
    );
    assert_eq!(s(&items[1].alias.as_ref().unwrap().name), "Q");
    assert!(matches!(
        parsed[2].kind,
        StmtKind::Use {
            kind: UseKind::Const,
            ..
        }
    ));
}

#[test]
fn class_with_everything() {
    let parsed = stmts(
        r#"<?php
        #[Entity]
        final class User extends Base implements A, B {
            use T1, T2 { T1::hello insteadof T2; T2::hello as protected greet; }
            const X = 1, Y = 2;
            final public const string NAME = 'u';
            public private(set) int $logins = 0;
            public string $email { get => strtolower($this->email); set(string $v) { $this->email = $v; } }
            public function __construct(private readonly string $first, protected ?int $age = null) {}
            abstract protected static function make(): static;
            public function list(): array { return []; }
        }"#,
    );
    let StmtKind::Class(class) = &parsed[0].kind else {
        panic!()
    };
    assert_eq!(class.attributes.len(), 1);
    assert!(class.modifiers.is_final);
    assert_eq!(class.members.len(), 8);
    let ClassMember::TraitUse { adaptations, .. } = &class.members[0] else {
        panic!()
    };
    assert_eq!(adaptations.len(), 2);
    let ClassMember::Property { modifiers, .. } = &class.members[3] else {
        panic!()
    };
    assert_eq!(modifiers.set_visibility, Some(Visibility::Private));
    let ClassMember::Property { items, .. } = &class.members[4] else {
        panic!()
    };
    assert_eq!(items[0].hooks.len(), 2);
    let ClassMember::Method(ctor) = &class.members[5] else {
        panic!()
    };
    assert!(ctor.params[0].modifiers.is_readonly);
    let ClassMember::Method(make) = &class.members[6] else {
        panic!()
    };
    assert!(make.body.is_none() && make.modifiers.is_abstract && make.modifiers.is_static);
}

#[test]
fn enums_and_interfaces() {
    let parsed = stmts(
        "<?php enum Suit: string implements HasColor { case Hearts = 'H'; case Default = 'D'; const Wild = self::Hearts; }
         interface I extends A, B { public function f(); }
         trait T { abstract public function g(); }",
    );
    let StmtKind::Class(e) = &parsed[0].kind else {
        panic!()
    };
    assert_eq!(e.kind, ClassKind::Enum);
    assert!(e.enum_type.is_some());
    assert_eq!(e.members.len(), 3);
    let StmtKind::Class(i) = &parsed[1].kind else {
        panic!()
    };
    assert_eq!((i.kind, i.extends.len()), (ClassKind::Interface, 2));
}

#[test]
fn types() {
    let parsed = stmts(
        "<?php function f(?int $a, A|B|null $b, A&B $c, (A&B)|null $d, A &$e, int ...$f): static|false {}",
    );
    let StmtKind::Function(f) = &parsed[0].kind else {
        panic!()
    };
    assert!(matches!(f.params[0].ty, Some(Type::Nullable(_))));
    assert!(matches!(&f.params[1].ty, Some(Type::Union(t)) if t.len() == 3));
    assert!(matches!(&f.params[2].ty, Some(Type::Intersection(t)) if t.len() == 2));
    assert!(
        matches!(&f.params[3].ty, Some(Type::Union(t)) if matches!(t[0], Type::Intersection(_)))
    );
    assert!(f.params[4].by_ref && matches!(f.params[4].ty, Some(Type::Named(_))));
    assert!(f.params[5].variadic);
}

#[test]
fn halt_compiler_stops_parsing() {
    let src = "<?php echo 1; __halt_compiler(); garbage ( {";
    let parsed = stmts(src);
    let StmtKind::HaltCompiler { data_offset } = parsed[1].kind else {
        panic!()
    };
    assert_eq!(&src[data_offset as usize..], " garbage ( {");
}

#[test]
fn attributes_on_constants() {
    let parsed = stmts("<?php #[Deprecated] const A = 1, B = 2;");
    assert!(
        matches!(&parsed[0].kind, StmtKind::Const { attributes, items } if attributes.len() == 1 && items.len() == 2)
    );
    let result = parse_with(b"<?php #[Deprecated] const A = 1;", PhpVersion::Php84);
    assert!(result.errors.iter().any(|e| e.message.contains("PHP 8.5")));
}

#[test]
fn keywords_as_names() {
    let parsed = stmts("<?php namespace fn { function readonly() {} } namespace self;");
    assert!(
        matches!(&parsed[0].kind, StmtKind::Namespace { name: Some(n), .. } if s(&n.text) == "fn")
    );
    let StmtKind::Namespace {
        body: Some(body), ..
    } = &parsed[0].kind
    else {
        panic!()
    };
    assert!(matches!(&body[0].kind, StmtKind::Function(f) if s(&f.name.name) == "readonly"));
    // gh9500: DNF types after `readonly`.
    stmts("<?php class A { readonly (B&C)|A $l; private readonly (B&C)|A $n; }");
}

#[test]
fn labels_goto_declare_static() {
    let parsed = stmts(
        "<?php declare(strict_types=1); start: goto start; function f() { static $n = 0, $m; }",
    );
    assert!(matches!(
        parsed[0].kind,
        StmtKind::Declare { body: None, .. }
    ));
    assert!(matches!(parsed[1].kind, StmtKind::Label(_)));
    assert!(matches!(parsed[2].kind, StmtKind::Goto(_)));
}

// ---------------------------------------------------------------------------
// Errors and recovery
// ---------------------------------------------------------------------------

#[test]
fn reports_errors_with_locations() {
    let result = parse_with(b"<?php\n$a = ;\necho 1", PhpVersion::LATEST);
    let messages: Vec<_> = result
        .errors
        .iter()
        .map(|e| (e.span.start, e.message.as_str()))
        .collect();
    assert_eq!(
        messages[0],
        (11, "syntax error: expected an expression, found ';'")
    );
    assert!(messages[1].1.contains("expected ';'"));
}

#[test]
fn recovers_and_keeps_parsing() {
    let result = parse_with(
        b"<?php f(; function ok() {} class C { public function m() { $x = ; } } echo 2;",
        PhpVersion::LATEST,
    );
    assert!(result.errors.len() >= 2);
    let kinds: Vec<_> = result
        .file
        .stmts
        .iter()
        .map(|s| match &s.kind {
            StmtKind::Function(_) => "function",
            StmtKind::Class(_) => "class",
            StmtKind::Echo(_) => "echo",
            _ => "other",
        })
        .collect();
    assert!(kinds.ends_with(&["function", "class", "echo"]), "{kinds:?}");
}

#[test]
fn deep_nesting_is_an_error_not_a_crash() {
    // Run on a thread with a small stack, so a missing depth limit shows up
    // as a crash in this test rather than passing by luck.
    let run = |src: String| {
        std::thread::Builder::new()
            .stack_size(4 * 1024 * 1024)
            .spawn(move || parse_with(src.as_bytes(), PhpVersion::LATEST).errors)
            .unwrap()
            .join()
            .expect("parser crashed")
    };
    let n = 20_000; // more than MAX_DEPTH
    for (open, close) in [
        ("[", "]"),
        ("(", ")"),
        ("{", "}"),
        ("!", ""),
        ("-", ""),
        ("$a = ", ""),
    ] {
        let src = format!("<?php {}1{};", open.repeat(n), close.repeat(n));
        let errs = run(src);
        assert!(
            errs.iter().any(|e| e.message.contains("nested too deeply")),
            "{open}: {errs:?}"
        );
    }
    let src = format!("<?php \"{}{}\";", "{$a[\"".repeat(n), "\"]}".repeat(n));
    assert!(!run(src).is_empty());
    // Up to PHP's own limit, deep nesting is accepted (php-src
    // stack_limit_013 nests 7,676 `~`), even on a 4 MiB stack.
    for n in [200, 7_676, 9_993] {
        let src = format!("<?php $x = {}1{};", "[".repeat(n), "]".repeat(n));
        assert!(run(src).is_empty(), "{n} nested [");
        let src = format!("<?php $x = {}1;", "~".repeat(n));
        assert!(run(src).is_empty(), "{n} nested ~");
    }
    let src = format!("<?php $x = {}1{};", "[".repeat(9_994), "]".repeat(9_994));
    assert!(!run(src).is_empty(), "PHP rejects 9,994 nested [");
}

#[test]
fn rules_found_in_php_src_tests() {
    // Each of these is valid in some position but not in this one; PHP
    // rejects all of them (php-src Zend/tests).
    for src in [
        "<?php global $$foo->bar;",
        "<?php readonly enum E {}",
        "<?php final trait T {}",
        "<?php const exit = 1;",
        "<?php const return = 1;",
        "<?php use Foo\\{};",
        "<?php use Foo\\{\\Baz};",
        "<?php use const Foo\\{A, const B};",
        "<?php unset(new Foo);",
        "<?php $x = (void) f();",
        "<?php for (; (void) true;);",
        "<?php trait T extends B {}",
        "<?php trait T implements I {}",
        "<?php interface I implements J {}",
        "<?php var_dump(list(1, 2));",
        "<?php function f() { const X = 1; }",
        "<?php function f() { #[A] const X = 1; }",
        "<?php if (1) { use Foo; }",
        "<?php class A { public ?static $x; }",
        "<?php class A { function __construct(var $x) {} }",
        "<?php $x = <<<EOT\n\t a\n\t EOT;",
        "<?php $x = <<<EOT\n  a\n\t\tEOT;",
    ] {
        assert!(!errors(src).is_empty(), "no error for {src:?}");
    }
    // ...while these are fine.
    for src in [
        "<?php global $a, $$b, ${'c'};",
        "<?php class C { const LIST = 1; }",
        "<?php use Foo\\{A, function b, const C};",
        "<?php (void) f(); for ((void) $a; $b; (void) $c) {}",
        "<?php foreach ($a as list($x, list($y))) {} list($a, list($b)) = $c;",
        "<?php namespace A { const X = 1; use B; }",
        "<?php function f(): static {}",
        // A compile error in PHP, not a syntax error: the compiler's job.
        "<?php function f(static $x) {}",
        "<?php if (1) { namespace\\f(); }",
        "<?php $x = <<<EOT\n\t\ta\n\tEOT;",
    ] {
        assert!(
            errors(src).is_empty(),
            "unexpected error for {src:?}: {:?}",
            errors(src)
        );
    }
}

#[test]
fn every_error_has_a_message() {
    for src in [
        "<?php }",
        "<?php class {",
        "<?php fn(",
        "<?php \"{$a",
        "<?php match($x) {",
        "<?php $a->;",
    ] {
        let errs = errors(src);
        assert!(!errs.is_empty(), "no error for {src:?}");
    }
}

#[test]
fn version_specific_expr() {
    assert_eq!(expr_v("$a | $b", PhpVersion::Php84), "(| $a $b)");
}
