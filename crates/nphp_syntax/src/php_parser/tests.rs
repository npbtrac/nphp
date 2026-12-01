//! Parser tests. Expressions are rendered as compact S-expressions, e.g.
//! `1 + 2 * 3` becomes `(+ 1 (* 2 3))`, which makes precedence visible.

use crate::php_parser::parse_source_with_version;
use crate::php_version::PhpVersion;
use crate::syntax_tree::*;

fn format_byte_string(byte_string: &ByteString) -> String {
    String::from_utf8_lossy(&byte_string.0).into_owned()
}

fn format_member(member_name: &MemberName) -> String {
    match member_name {
        MemberName::Ident(ident_node) => format_byte_string(&ident_node.name_text),
        MemberName::Expr(name_expr) => format!("{{{}}}", format_sexp(name_expr)),
    }
}

fn format_arg_list(arg_list: &ArgItemList) -> String {
    match arg_list {
        ArgItemList::FirstClassCallable => "...".into(),
        ArgItemList::List(arg_items) => arg_items
            .iter()
            .map(|arg_node| {
                let mut out_text = String::new();
                if let Some(arg_name) = &arg_node.arg_name {
                    out_text.push_str(&format!("{}: ", format_byte_string(&arg_name.name_text)));
                }
                if arg_node.is_spread {
                    out_text.push_str("...");
                }
                out_text.push_str(&format_sexp(&arg_node.value_expr));
                out_text
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn format_array_items(array_items: &[Option<ArrayItem>]) -> String {
    array_items
        .iter()
        .map(|array_slot| match array_slot {
            None => "_".into(),
            Some(array_item) => {
                let mut out_text = String::new();
                if array_item.is_spread {
                    out_text.push_str("...");
                }
                if let Some(key_expr) = &array_item.key_expr {
                    out_text.push_str(&format!("{} => ", format_sexp(key_expr)));
                }
                if array_item.by_ref {
                    out_text.push('&');
                }
                out_text.push_str(&format_sexp(&array_item.value_expr));
                out_text
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn get_binary_op_text(binary_op: BinaryOp) -> &'static str {
    use BinaryOp::*;
    match binary_op {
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

pub(crate) fn format_sexp(expr_node: &ExprNode) -> String {
    use ExprKind::*;
    match &expr_node.expr_kind {
        Variable(var_name) => format!("${}", format_byte_string(var_name)),
        VariableVariable(inner_expr) => format!("${{{}}}", format_sexp(inner_expr)),
        Name(name_node) => format_byte_string(&name_node.name_text),
        Int(int_value) => int_value.to_string(),
        Float(float_value) => format!("{float_value:?}"),
        String(byte_string) => format!("{:?}", format_byte_string(byte_string)),
        Interpolated(part_items) | ShellExec(part_items) => {
            let part_text_items: Vec<_> = part_items
                .iter()
                .map(|string_part| match string_part {
                    StringPart::Literal(byte_string) => {
                        format!("{:?}", format_byte_string(byte_string))
                    }
                    StringPart::Expr(part_expr) => format_sexp(part_expr),
                })
                .collect();
            let tag_text = if matches!(expr_node.expr_kind, ShellExec(_)) {
                "shell"
            } else {
                "interp"
            };
            format!("({tag_text} {})", part_text_items.join(" "))
        }
        MagicConst(magic_const) => format!("__{magic_const:?}__").to_uppercase(),
        Array { array_items, .. } => format!("[{}]", format_array_items(array_items)),
        List(list_items) => format!("(list {})", format_array_items(list_items)),
        Unary {
            unary_op,
            operand_expr,
        } => {
            let op_text = match unary_op {
                UnaryOp::Not => "!",
                UnaryOp::Neg => "-",
                UnaryOp::Plus => "+",
                UnaryOp::BitNot => "~",
                UnaryOp::Silence => "@",
            };
            format!("({op_text} {})", format_sexp(operand_expr))
        }
        Binary {
            binary_op,
            left_expr,
            right_expr,
        } => format!(
            "({} {} {})",
            get_binary_op_text(*binary_op),
            format_sexp(left_expr),
            format_sexp(right_expr)
        ),
        Assign {
            target_expr,
            value_expr,
        } => format!(
            "(= {} {})",
            format_sexp(target_expr),
            format_sexp(value_expr)
        ),
        AssignRef {
            target_expr,
            value_expr,
        } => format!(
            "(=& {} {})",
            format_sexp(target_expr),
            format_sexp(value_expr)
        ),
        CompoundAssign {
            binary_op,
            target_expr,
            value_expr,
        } => {
            format!(
                "({}= {} {})",
                get_binary_op_text(*binary_op),
                format_sexp(target_expr),
                format_sexp(value_expr)
            )
        }
        IncDec {
            inc_dec_op,
            operand_expr,
        } => format!("({inc_dec_op:?} {})", format_sexp(operand_expr)),
        Ternary {
            condition_expr,
            then_expr,
            else_expr,
        } => match then_expr {
            Some(then_node) => format!(
                "(? {} {} {})",
                format_sexp(condition_expr),
                format_sexp(then_node),
                format_sexp(else_expr)
            ),
            None => format!(
                "(?: {} {})",
                format_sexp(condition_expr),
                format_sexp(else_expr)
            ),
        },
        Cast {
            cast_kind,
            operand_expr,
        } => format!(
            "(({}) {})",
            format!("{cast_kind:?}").to_lowercase(),
            format_sexp(operand_expr)
        ),
        InstanceOf {
            operand_expr,
            class_expr,
        } => format!(
            "(instanceof {} {})",
            format_sexp(operand_expr),
            format_sexp(class_expr)
        ),
        Isset(isset_items) => format!(
            "(isset {})",
            isset_items
                .iter()
                .map(format_sexp)
                .collect::<Vec<_>>()
                .join(" ")
        ),
        Empty(inner_expr) => format!("(empty {})", format_sexp(inner_expr)),
        Eval(inner_expr) => format!("(eval {})", format_sexp(inner_expr)),
        Include {
            include_kind,
            path_expr,
        } => {
            format!(
                "({} {})",
                format!("{include_kind:?}").to_lowercase(),
                format_sexp(path_expr)
            )
        }
        Exit(exit_arg) => match exit_arg {
            Some(arg_expr) => format!("(exit {})", format_sexp(arg_expr)),
            None => "(exit)".into(),
        },
        Print(inner_expr) => format!("(print {})", format_sexp(inner_expr)),
        Clone {
            operand_expr,
            with_expr,
        } => match with_expr {
            Some(with_node) => format!(
                "(clone {} {})",
                format_sexp(operand_expr),
                format_sexp(with_node)
            ),
            None => format!("(clone {})", format_sexp(operand_expr)),
        },
        Throw(inner_expr) => format!("(throw {})", format_sexp(inner_expr)),
        Yield {
            key_expr,
            value_expr,
        } => match (key_expr, value_expr) {
            (Some(key_node), Some(value_node)) => format!(
                "(yield {} => {})",
                format_sexp(key_node),
                format_sexp(value_node)
            ),
            (None, Some(value_node)) => format!("(yield {})", format_sexp(value_node)),
            _ => "(yield)".into(),
        },
        YieldFrom(inner_expr) => format!("(yield-from {})", format_sexp(inner_expr)),
        Call {
            callee_expr,
            arg_items: arg_list,
        } => format!(
            "(call {} {})",
            format_sexp(callee_expr),
            format_arg_list(arg_list)
        )
        .replace(" )", ")"),
        MethodCall {
            object_expr,
            method_name,
            arg_items: arg_list,
            is_nullsafe,
        } => {
            let arrow_text = if *is_nullsafe { "?->" } else { "->" };
            format!(
                "({arrow_text}call {} {} {})",
                format_sexp(object_expr),
                format_member(method_name),
                format_arg_list(arg_list)
            )
            .replace(" )", ")")
        }
        PropertyFetch {
            object_expr,
            property_name,
            is_nullsafe,
        } => {
            let arrow_text = if *is_nullsafe { "?->" } else { "->" };
            format!(
                "({arrow_text} {} {})",
                format_sexp(object_expr),
                format_member(property_name)
            )
        }
        StaticCall {
            class_expr,
            method_name,
            arg_items: arg_list,
        } => format!(
            "(::call {} {} {})",
            format_sexp(class_expr),
            format_member(method_name),
            format_arg_list(arg_list)
        )
        .replace(" )", ")"),
        StaticPropertyFetch {
            class_expr,
            property_expr,
        } => {
            format!(
                "(::$ {} {})",
                format_sexp(class_expr),
                format_sexp(property_expr)
            )
        }
        ClassConstFetch {
            class_expr,
            const_name,
        } => format!(
            "(:: {} {})",
            format_sexp(class_expr),
            format_member(const_name)
        ),
        ArrayDim {
            array_expr,
            index_expr,
        } => match index_expr {
            Some(index_node) => format!(
                "(dim {} {})",
                format_sexp(array_expr),
                format_sexp(index_node)
            ),
            None => format!("(dim {})", format_sexp(array_expr)),
        },
        New {
            new_class,
            arg_items: arg_list,
        } => {
            let class_text = match new_class {
                NewClass::Expr(class_node) => format_sexp(class_node),
                NewClass::Anonymous(_) => "class{}".into(),
            };
            match arg_list {
                Some(arg_node) => {
                    format!("(new {class_text} {})", format_arg_list(arg_node)).replace(" )", ")")
                }
                None => format!("(new {class_text})"),
            }
        }
        Closure(closure_node) => format!(
            "({}closure {} use({}))",
            if closure_node.is_static {
                "static "
            } else {
                ""
            },
            closure_node.param_items.len(),
            closure_node
                .use_items
                .iter()
                .map(|use_item| format_byte_string(&use_item.var_name.name_text))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        ArrowFn(arrow_fn) => format!(
            "(fn {} => {})",
            arrow_fn.param_items.len(),
            format_sexp(&arrow_fn.body_expr)
        ),
        Match {
            subject_expr,
            arm_items,
        } => {
            let arm_text_items: Vec<_> = arm_items
                .iter()
                .map(|match_arm| match &match_arm.condition_items {
                    None => format!("default => {}", format_sexp(&match_arm.body_expr)),
                    Some(condition_items) => format!(
                        "{} => {}",
                        condition_items
                            .iter()
                            .map(format_sexp)
                            .collect::<Vec<_>>()
                            .join(", "),
                        format_sexp(&match_arm.body_expr)
                    ),
                })
                .collect();
            format!(
                "(match {} {})",
                format_sexp(subject_expr),
                arm_text_items.join("; ")
            )
        }
        Error => "ERROR".into(),
    }
}

/// Parses `<?php <code>;` and returns the single expression statement.
fn parse_expr_sexp(php_code: &str) -> String {
    let php_version = PhpVersion::LATEST_VERSION;
    let source_text = format!("<?php {php_code};");
    let parse_result = parse_source_with_version(source_text.as_bytes(), php_version);
    assert!(
        parse_result.error_items.is_empty(),
        "errors in {php_code:?}: {:?}",
        parse_result.error_items
    );
    match &parse_result.source_file.stmt_items[..] {
        [
            StmtNode {
                stmt_kind: StmtKind::Expr(expr_node),
                ..
            },
        ] => format_sexp(expr_node),
        other_items => panic!("expected one expression statement, got {other_items:#?}"),
    }
}

fn collect_error_message_items(php_code: &str) -> Vec<String> {
    parse_source_with_version(php_code.as_bytes(), PhpVersion::LATEST_VERSION)
        .error_items
        .into_iter()
        .map(|error_item| error_item.error_message)
        .collect()
}

fn parse_stmt_items(php_code: &str) -> Vec<StmtNode> {
    let parse_result = parse_source_with_version(php_code.as_bytes(), PhpVersion::LATEST_VERSION);
    assert!(
        parse_result.error_items.is_empty(),
        "errors: {:?}",
        parse_result.error_items
    );
    parse_result.source_file.stmt_items
}

// ---------------------------------------------------------------------------
// Precedence and associativity
// ---------------------------------------------------------------------------

#[test]
fn check_arithmetic_precedence() {
    assert_eq!(parse_expr_sexp("1 + 2 * 3"), "(+ 1 (* 2 3))");
    assert_eq!(parse_expr_sexp("1 - 2 - 3"), "(- (- 1 2) 3)");
    assert_eq!(parse_expr_sexp("2 ** 3 ** 2"), "(** 2 (** 3 2))");
    assert_eq!(parse_expr_sexp("-2 ** 2"), "(- (** 2 2))");
    assert_eq!(
        parse_expr_sexp("1 + 2 . 'x'"),
        "(. (+ 1 2) \"x\")",
        "PHP 8: + binds tighter than ."
    );
    assert_eq!(parse_expr_sexp("'a' . 1 << 2"), "(. \"a\" (<< 1 2))");
    assert_eq!(parse_expr_sexp("$a % 2 * 3"), "(* (% $a 2) 3)");
}

#[test]
fn check_logical_precedence() {
    assert_eq!(parse_expr_sexp("$a || $b && $c"), "(|| $a (&& $b $c))");
    assert_eq!(parse_expr_sexp("$a or $b and $c"), "(or $a (and $b $c))");
    assert_eq!(parse_expr_sexp("$a xor $b or $c"), "(or (xor $a $b) $c)");
    assert_eq!(
        parse_expr_sexp("$a | $b ^ $c & $d"),
        "(| $a (^ $b (& $c $d)))"
    );
    assert_eq!(
        parse_expr_sexp("$a == $b && $c < $d"),
        "(&& (== $a $b) (< $c $d))"
    );
    assert_eq!(parse_expr_sexp("$a ?? $b ?? $c"), "(?? $a (?? $b $c))");
    assert_eq!(parse_expr_sexp("$a ?? $b || $c"), "(?? $a (|| $b $c))");
}

#[test]
fn check_assignment_binds_to_the_variable_on_its_left() {
    assert_eq!(parse_expr_sexp("$a = $b = 3"), "(= $a (= $b 3))");
    assert_eq!(parse_expr_sexp("$a = $b or $c"), "(or (= $a $b) $c)");
    assert_eq!(parse_expr_sexp("$a = $b || $c"), "(= $a (|| $b $c))");
    assert_eq!(parse_expr_sexp("!$a = f()"), "(! (= $a (call f)))");
    assert_eq!(parse_expr_sexp("$x && $y = 5"), "(&& $x (= $y 5))");
    assert_eq!(parse_expr_sexp("$a += $b ??= 1"), "(+= $a (??= $b 1))");
    assert_eq!(parse_expr_sexp("$a = &$b"), "(=& $a $b)");
    assert_eq!(parse_expr_sexp("[$a, [, $b]] = $c"), "(= [$a [_ $b]] $c)");
    assert_eq!(
        parse_expr_sexp("list('k' => $v) = $c"),
        "(= (list \"k\" => $v) $c)"
    );
}

#[test]
fn check_unary_operator() {
    assert_eq!(parse_expr_sexp("!$a instanceof B"), "(! (instanceof $a B))");
    assert_eq!(parse_expr_sexp("!$a && $b"), "(&& (! $a) $b)");
    assert_eq!(parse_expr_sexp("-$a * 2"), "(* (- $a) 2)");
    assert_eq!(parse_expr_sexp("(int) $a + 1"), "(+ ((int) $a) 1)");
    assert_eq!(parse_expr_sexp("@$a[0] ?? 1"), "(?? (@ (dim $a 0)) 1)");
    assert_eq!(parse_expr_sexp("++$a[0]"), "(PreInc (dim $a 0))");
    assert_eq!(parse_expr_sexp("$a++ + 1"), "(+ (PostInc $a) 1)");
    assert_eq!(parse_expr_sexp("print $a and $b"), "(and (print $a) $b)");
}

#[test]
fn check_ternary_operator() {
    assert_eq!(parse_expr_sexp("$a ? $b : $c"), "(? $a $b $c)");
    assert_eq!(parse_expr_sexp("$a ?: $c"), "(?: $a $c)");
    assert_eq!(
        parse_expr_sexp("$a ? 1 : ($b ? 2 : 3)"),
        "(? $a 1 (? $b 2 3))"
    );
    assert_eq!(
        parse_expr_sexp("($a ? 1 : 2) ? 3 : 4"),
        "(? (? $a 1 2) 3 4)"
    );
    assert_eq!(
        parse_expr_sexp("$a ?: $b ?: $c"),
        "(?: (?: $a $b) $c)",
        "chained short ternary is allowed"
    );
    assert_eq!(parse_expr_sexp("$a = $b ? 1 : 2"), "(= $a (? $b 1 2))");
    assert!(
        collect_error_message_items("<?php $a ? 1 : $b ? 2 : 3;")
            .iter()
            .any(|error_message| error_message.contains("nested ternary"))
    );
}

#[test]
fn check_comparison_cannot_be_chained() {
    assert!(
        collect_error_message_items("<?php 1 < 2 < 3;")
            .iter()
            .any(|error_message| error_message.contains("cannot be chained"))
    );
    assert!(
        collect_error_message_items("<?php $a == $b == $c;")
            .iter()
            .any(|error_message| error_message.contains("cannot be chained"))
    );
    assert_eq!(parse_expr_sexp("$a == $b < $c"), "(== $a (< $b $c))");
}

#[test]
fn check_pipe_operator() {
    assert_eq!(
        parse_expr_sexp("$x |> trim(...) |> strlen(...)"),
        "(|> (|> $x (call trim ...)) (call strlen ...))"
    );
    assert_eq!(
        parse_expr_sexp("$a . $b |> f(...)"),
        "(|> (. $a $b) (call f ...))"
    );
    assert_eq!(
        parse_expr_sexp("$x |> f(...) == 3"),
        "(== (|> $x (call f ...)) 3)"
    );
}

#[test]
fn check_include_and_throw_take_everything_to_their_right() {
    assert_eq!(
        parse_expr_sexp("include 'a' . 'b'"),
        "(include (. \"a\" \"b\"))"
    );
    assert_eq!(
        parse_expr_sexp("require_once __DIR__ . '/x.php'"),
        "(requireonce (. __DIR__ \"/x.php\"))"
    );
    assert_eq!(
        parse_expr_sexp("$a ?? throw new E()"),
        "(?? $a (throw (new E)))"
    );
}

// ---------------------------------------------------------------------------
// Postfix chains, calls and `new`
// ---------------------------------------------------------------------------

#[test]
fn check_member_access_chain() {
    assert_eq!(parse_expr_sexp("$a->b->c()"), "(->call (-> $a b) c)");
    assert_eq!(parse_expr_sexp("$a?->b()?->c"), "(?-> (?->call $a b) c)");
    assert_eq!(parse_expr_sexp("$a->$b"), "(-> $a {$b})");
    assert_eq!(
        parse_expr_sexp("$a->{'b' . 'c'}()"),
        "(->call $a {(. \"b\" \"c\")})"
    );
    assert_eq!(parse_expr_sexp("$a->list"), "(-> $a list)");
    assert_eq!(parse_expr_sexp("$a[0][] = 1"), "(= (dim (dim $a 0)) 1)");
    assert_eq!(parse_expr_sexp("$$a['b']"), "(dim ${$a} \"b\")");
    assert_eq!(parse_expr_sexp("${'a' . 'b'}"), "${(. \"a\" \"b\")}");
}

#[test]
fn check_static_access() {
    assert_eq!(parse_expr_sexp("Foo::bar()"), "(::call Foo bar)");
    assert_eq!(parse_expr_sexp("Foo::BAR"), "(:: Foo BAR)");
    assert_eq!(parse_expr_sexp("Foo::class"), "(:: Foo class)");
    assert_eq!(parse_expr_sexp("Foo::$bar"), "(::$ Foo $bar)");
    assert_eq!(parse_expr_sexp("Foo::$bar()"), "(::call Foo {$bar})");
    assert_eq!(parse_expr_sexp("static::new()"), "(::call static new)");
    assert_eq!(parse_expr_sexp("$obj::CONSTANT"), "(:: $obj CONSTANT)");
    assert_eq!(parse_expr_sexp("Foo::{$name}"), "(:: Foo {$name})");
    assert_eq!(
        parse_expr_sexp("\\App\\Foo::list()"),
        "(::call \\App\\Foo list)"
    );
}

#[test]
fn check_call_and_argument() {
    assert_eq!(parse_expr_sexp("f(1, ...$rest)"), "(call f 1, ...$rest)");
    assert_eq!(
        parse_expr_sexp("f(name: 1, array: 2)"),
        "(call f name: 1, array: 2)"
    );
    assert_eq!(parse_expr_sexp("strlen(...)"), "(call strlen ...)");
    assert_eq!(
        parse_expr_sexp("$obj->method(...)"),
        "(->call $obj method ...)"
    );
    assert_eq!(parse_expr_sexp("f(1,)"), "(call f 1)");
    assert_eq!(parse_expr_sexp("'strlen'('x')"), "(call \"strlen\" \"x\")");
    assert_eq!(
        parse_expr_sexp("(function () {})()"),
        "(call (closure 0 use()))"
    );
    assert_eq!(parse_expr_sexp("namespace\\f()"), "(call namespace\\f)");
}

#[test]
fn check_new_expression() {
    assert_eq!(parse_expr_sexp("new Foo"), "(new Foo)");
    assert_eq!(parse_expr_sexp("new Foo(1)"), "(new Foo 1)");
    assert_eq!(
        parse_expr_sexp("new Foo()->bar()"),
        "(->call (new Foo) bar)",
        "PHP 8.4"
    );
    assert_eq!(parse_expr_sexp("new $cls->name"), "(new (-> $cls name))");
    // Found in Laravel.
    assert_eq!(
        parse_expr_sexp("new static::$builder($q)"),
        "(new (::$ static $builder) $q)"
    );
    assert_eq!(
        parse_expr_sexp("new static::$classes[static::class]($m)"),
        "(new (dim (::$ static $classes) (:: static class)) $m)"
    );
    assert_eq!(
        parse_expr_sexp("new Foo::$a->b"),
        "(new (-> (::$ Foo $a) b))"
    );
    assert_eq!(parse_expr_sexp("new static"), "(new static)");
    assert_eq!(
        parse_expr_sexp("new (trim(' A '))"),
        "(new (call trim \" A \"))"
    );
    assert_eq!(parse_expr_sexp("new class(1) { }"), "(new class{} 1)");
    assert_eq!(parse_expr_sexp("new readonly class { }"), "(new class{})");
}

#[test]
fn check_clone_expression() {
    assert_eq!(parse_expr_sexp("clone $a->b"), "(clone (-> $a b))");
    assert_eq!(parse_expr_sexp("clone($a)"), "(clone $a)");
    // Parentheses belong to the operand unless they form an argument list
    // (php-src lazy_objects/gh20905, indirect_method_call_004).
    assert_eq!(
        parse_expr_sexp("clone (new A)->z"),
        "(clone (-> (new A) z))"
    );
    assert_eq!(
        parse_expr_sexp("clone($a)->foo()"),
        "(clone (->call $a foo))"
    );
    assert_eq!(parse_expr_sexp("clone($a,)"), "(clone $a)");
    assert_eq!(
        parse_expr_sexp("clone($a, ['x' => 1])"),
        "(clone $a [\"x\" => 1])",
        "PHP 8.5"
    );
}

#[test]
fn check_closure_and_arrow_function() {
    assert_eq!(
        parse_expr_sexp("function ($a) use ($b, &$c) { return 1; }"),
        "(closure 1 use(b c))"
    );
    assert_eq!(
        parse_expr_sexp("static fn($x) => $x * 2"),
        "(fn 1 => (* $x 2))"
    );
    assert_eq!(parse_expr_sexp("fn() => $a or $b"), "(fn 0 => (or $a $b))");
    assert_eq!(
        parse_expr_sexp("#[Pure] fn(int ...$x): int => 1"),
        "(fn 1 => 1)"
    );
    assert_eq!(
        parse_expr_sexp("array_map(fn($x) => $x + 1, $list)"),
        "(call array_map (fn 1 => (+ $x 1)), $list)"
    );
}

#[test]
fn check_match_expression() {
    assert_eq!(
        parse_expr_sexp("match ($x) { 1, 2 => 'a', default => 'b', }"),
        "(match $x 1, 2 => \"a\"; default => \"b\")"
    );
}

#[test]
fn check_yield_expression() {
    assert_eq!(parse_expr_sexp("yield"), "(yield)");
    assert_eq!(parse_expr_sexp("yield $v"), "(yield $v)");
    assert_eq!(parse_expr_sexp("yield $k => $v"), "(yield $k => $v)");
    assert_eq!(parse_expr_sexp("$x = yield $v"), "(= $x (yield $v))");
    assert_eq!(
        parse_expr_sexp("yield from gen()"),
        "(yield-from (call gen))"
    );
    // php-src generators/yield_unary_precedence
    assert_eq!(parse_expr_sexp("yield * -1"), "(* (yield) (- 1))");
    assert_eq!(parse_expr_sexp("yield -1"), "(yield (- 1))");
    assert_eq!(parse_expr_sexp("f(yield)"), "(call f (yield))");
}

#[test]
fn check_keyword_expression() {
    assert_eq!(parse_expr_sexp("isset($a, $b[0])"), "(isset $a (dim $b 0))");
    assert_eq!(parse_expr_sexp("empty($a)"), "(empty $a)");
    assert_eq!(parse_expr_sexp("exit"), "(exit)");
    assert_eq!(parse_expr_sexp("die('x')"), "(exit \"x\")");
    // PHP 8.4: exit() is a function.
    assert_eq!(parse_expr_sexp("exit(...)"), "(call exit ...)");
    assert_eq!(parse_expr_sexp("exit(status: 1)"), "(call exit status: 1)");
    assert_eq!(parse_expr_sexp("readonly()"), "(call readonly)");
    // PHP 8.5: clone() is a function.
    assert_eq!(parse_expr_sexp("clone(...)"), "(call clone ...)");
    assert_eq!(
        parse_expr_sexp("clone(object: $a)"),
        "(call clone object: $a)"
    );
    assert_eq!(parse_expr_sexp("array(1, 'a' => &$b)"), "[1 \"a\" => &$b]");
    assert_eq!(parse_expr_sexp("[...$a, ...$b]"), "[...$a ...$b]");
    assert_eq!(
        parse_expr_sexp("__LINE__ + __CLASS__"),
        "(+ __LINE__ __CLASS__)"
    );
    assert_eq!(parse_expr_sexp("(void) f()"), "((void) (call f))");
}

// ---------------------------------------------------------------------------
// Literals and strings
// ---------------------------------------------------------------------------

#[test]
fn check_number_literal() {
    assert_eq!(
        parse_expr_sexp("0x1F + 0b11 + 0o7 + 017 + 1_000"),
        "(+ (+ (+ (+ 31 3) 7) 15) 1000)"
    );
    assert_eq!(
        parse_expr_sexp("9223372036854775808"),
        "9.223372036854776e18"
    );
    assert_eq!(parse_expr_sexp("1.5e3"), "1500.0");
}

#[test]
fn check_string_escape() {
    assert_eq!(parse_expr_sexp(r"'a\'b\\c\n'"), r#""a'b\\c\\n""#);
    assert_eq!(
        parse_expr_sexp(r#""\t\x41\101\u{1F418}\$x\q""#),
        "\"\\tAA🐘$x\\\\q\""
    );
    assert_eq!(
        parse_expr_sexp(r#""\{$x}""#),
        r#"(interp "\\{" $x "}")"#,
        "backslash-brace does not start the brace syntax"
    );
}

#[test]
fn check_simple_interpolation() {
    assert_eq!(
        parse_expr_sexp(r#""Hi $name!""#),
        r#"(interp "Hi " $name "!")"#
    );
    assert_eq!(
        parse_expr_sexp(r#""$a[key] $a[0] $a[-1] $a[$i] $a[01]""#),
        r#"(interp (dim $a "key") " " (dim $a 0) " " (dim $a -1) " " (dim $a $i) " " (dim $a "01"))"#
    );
    assert_eq!(
        parse_expr_sexp(r#""$obj->name->x""#),
        r#"(interp (-> $obj name) "->x")"#
    );
    // php-src numeric_strings/neg_num_string
    assert_eq!(
        parse_expr_sexp(r#""$a[-0] $a[0x0] $a[1_0] $a[9223372036854775808]""#),
        r#"(interp (dim $a "-0") " " (dim $a "0x0") " " (dim $a "1_0") " " (dim $a "9223372036854775808"))"#
    );
    assert_eq!(
        parse_expr_sexp(r#"b"bin $x" . b'raw'"#),
        r#"(. (interp "bin " $x) "raw")"#
    );
    assert_eq!(
        parse_expr_sexp(r#""$obj?->name""#),
        r#"(interp (?-> $obj name))"#
    );
    assert_eq!(parse_expr_sexp(r#""cost: $""#), r#""cost: $""#);
}

#[test]
fn check_complex_interpolation() {
    assert_eq!(
        parse_expr_sexp(r#""{$a['b']["c"]}""#),
        r#"(interp (dim (dim $a "b") "c"))"#
    );
    assert_eq!(
        parse_expr_sexp(r#""{$obj->get(1)} done""#),
        r#"(interp (->call $obj get 1) " done")"#
    );
    assert_eq!(
        parse_expr_sexp(r#""${name} ${arr['k']} ${'x' . $y}""#),
        r#"(interp $name " " (dim $arr "k") " " ${(. "x" $y)})"#
    );
    assert_eq!(parse_expr_sexp("`ls $dir`"), r#"(shell "ls " $dir)"#);
    // A keyword is still a variable name inside ${...} (php-src expect_020).
    assert_eq!(
        parse_expr_sexp(r#""${var} ${var[1]}""#),
        r#"(interp $var " " (dim $var 1))"#
    );
}

#[test]
fn check_heredoc_removes_closing_indentation() {
    let heredoc_code = "<<<EOT\n    <p>\n      $name\n    </p>\n    EOT";
    assert_eq!(
        parse_expr_sexp(heredoc_code),
        r#"(interp "<p>\n  " $name "\n</p>")"#
    );
    assert_eq!(
        parse_expr_sexp("<<<'RAW'\n  a $b\n   c\n  RAW"),
        r#""a $b\n c""#
    );
    assert_eq!(parse_expr_sexp("<<<EOT\nEOT"), r#""""#);
    assert_eq!(
        parse_expr_sexp("<<<EOT\n\\\"q\\\" {$a}\nEOT"),
        r#"(interp "\\\"q\\\" " $a)"#
    );
    assert!(
        collect_error_message_items("<?php <<<EOT\n  a\n    EOT;")
            .iter()
            .any(|error_message| error_message.contains("indentation"))
    );
}

// ---------------------------------------------------------------------------
// Statements and declarations
// ---------------------------------------------------------------------------

#[test]
fn check_alternative_syntax_and_template() {
    let stmt_items = parse_stmt_items(
        "<ul><?php foreach ($xs as $k => &$x): ?><li><?= $x ?></li><?php endforeach ?></ul>",
    );
    assert!(matches!(stmt_items[0].stmt_kind, StmtKind::InlineHtml(_)));
    let StmtKind::Foreach {
        key_expr,
        by_ref,
        body_items,
        ..
    } = &stmt_items[1].stmt_kind
    else {
        panic!()
    };
    assert!(key_expr.is_some() && *by_ref);
    assert!(matches!(body_items[0].stmt_kind, StmtKind::InlineHtml(_)));
    assert!(matches!(body_items[1].stmt_kind, StmtKind::Echo(_)));
    assert!(matches!(stmt_items[2].stmt_kind, StmtKind::InlineHtml(_)));
}

#[test]
fn check_if_elseif_else() {
    let stmt_items =
        parse_stmt_items("<?php if ($a) f(); elseif ($b) { g(); } else if ($c) h(); else i();");
    let StmtKind::If {
        elseif_items,
        else_items,
        ..
    } = &stmt_items[0].stmt_kind
    else {
        panic!()
    };
    assert_eq!(elseif_items.len(), 1);
    // `else if` is an `else` containing an `if`.
    assert!(matches!(
        else_items.as_deref(),
        Some([StmtNode {
            stmt_kind: StmtKind::If { .. },
            ..
        }])
    ));
}

#[test]
fn check_namespace_and_use() {
    let stmt_items = parse_stmt_items(
        "<?php namespace App\\Http; use Foo\\{Bar, Baz as Q, function helper}; use const A\\B; use \\X as Y;",
    );
    let StmtKind::Use { use_items, .. } = &stmt_items[1].stmt_kind else {
        panic!()
    };
    let name_items: Vec<_> = use_items
        .iter()
        .map(|use_item| {
            (
                format_byte_string(&use_item.imported_name.name_text),
                use_item.use_kind,
            )
        })
        .collect();
    assert_eq!(
        name_items,
        vec![
            ("Foo\\Bar".into(), UseKind::Normal),
            ("Foo\\Baz".into(), UseKind::Normal),
            ("Foo\\helper".into(), UseKind::Function),
        ]
    );
    assert_eq!(
        format_byte_string(&use_items[1].alias_name.as_ref().unwrap().name_text),
        "Q"
    );
    assert!(matches!(
        stmt_items[2].stmt_kind,
        StmtKind::Use {
            use_kind: UseKind::Const,
            ..
        }
    ));
}

#[test]
fn check_class_with_everything() {
    let stmt_items = parse_stmt_items(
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
    let StmtKind::Class(class_decl) = &stmt_items[0].stmt_kind else {
        panic!()
    };
    assert_eq!(class_decl.attribute_items.len(), 1);
    assert!(class_decl.modifier_set.is_final);
    assert_eq!(class_decl.member_items.len(), 8);
    let ClassMember::TraitUse {
        adaptation_items, ..
    } = &class_decl.member_items[0]
    else {
        panic!()
    };
    assert_eq!(adaptation_items.len(), 2);
    let ClassMember::Property { modifier_set, .. } = &class_decl.member_items[3] else {
        panic!()
    };
    assert_eq!(modifier_set.set_visibility, Some(MemberVisibility::Private));
    let ClassMember::Property { property_items, .. } = &class_decl.member_items[4] else {
        panic!()
    };
    assert_eq!(property_items[0].hook_items.len(), 2);
    let ClassMember::Method(ctor_method) = &class_decl.member_items[5] else {
        panic!()
    };
    assert!(ctor_method.param_items[0].modifier_set.is_readonly);
    let ClassMember::Method(make_method) = &class_decl.member_items[6] else {
        panic!()
    };
    assert!(
        make_method.body_items.is_none()
            && make_method.modifier_set.is_abstract
            && make_method.modifier_set.is_static
    );
}

#[test]
fn check_enum_and_interface() {
    let stmt_items = parse_stmt_items(
        "<?php enum Suit: string implements HasColor { case Hearts = 'H'; case Default = 'D'; const Wild = self::Hearts; }
         interface I extends A, B { public function f(); }
         trait T { abstract public function g(); }",
    );
    let StmtKind::Class(enum_decl) = &stmt_items[0].stmt_kind else {
        panic!()
    };
    assert_eq!(enum_decl.class_kind, ClassKind::Enum);
    assert!(enum_decl.enum_type.is_some());
    assert_eq!(enum_decl.member_items.len(), 3);
    let StmtKind::Class(interface_decl) = &stmt_items[1].stmt_kind else {
        panic!()
    };
    assert_eq!(
        (
            interface_decl.class_kind,
            interface_decl.parent_name_items.len()
        ),
        (ClassKind::Interface, 2)
    );
}

#[test]
fn check_type_declaration() {
    let stmt_items = parse_stmt_items(
        "<?php function f(?int $a, A|B|null $b, A&B $c, (A&B)|null $d, A &$e, int ...$f): static|false {}",
    );
    let StmtKind::Function(function_decl) = &stmt_items[0].stmt_kind else {
        panic!()
    };
    assert!(matches!(
        function_decl.param_items[0].param_type,
        Some(TypeNode::Nullable(_))
    ));
    assert!(
        matches!(&function_decl.param_items[1].param_type, Some(TypeNode::Union(type_items)) if type_items.len() == 3)
    );
    assert!(
        matches!(&function_decl.param_items[2].param_type, Some(TypeNode::Intersection(type_items)) if type_items.len() == 2)
    );
    assert!(
        matches!(&function_decl.param_items[3].param_type, Some(TypeNode::Union(type_items)) if matches!(type_items[0], TypeNode::Intersection(_)))
    );
    assert!(
        function_decl.param_items[4].by_ref
            && matches!(
                function_decl.param_items[4].param_type,
                Some(TypeNode::Named(_))
            )
    );
    assert!(function_decl.param_items[5].is_variadic);
}

#[test]
fn check_halt_compiler_stops_parsing() {
    let source_text = "<?php echo 1; __halt_compiler(); garbage ( {";
    let stmt_items = parse_stmt_items(source_text);
    let StmtKind::HaltCompiler { data_offset } = stmt_items[1].stmt_kind else {
        panic!()
    };
    assert_eq!(&source_text[data_offset as usize..], " garbage ( {");
}

#[test]
fn check_attribute_on_constant() {
    let stmt_items = parse_stmt_items("<?php #[Deprecated] const A = 1, B = 2;");
    assert!(
        matches!(&stmt_items[0].stmt_kind, StmtKind::Const { attribute_items, const_items } if attribute_items.len() == 1 && const_items.len() == 2)
    );
}

#[test]
fn check_keyword_as_name() {
    let stmt_items =
        parse_stmt_items("<?php namespace fn { function readonly() {} } namespace self;");
    assert!(
        matches!(&stmt_items[0].stmt_kind, StmtKind::Namespace { namespace_name: Some(namespace_name), .. } if format_byte_string(&namespace_name.name_text) == "fn")
    );
    let StmtKind::Namespace {
        body_items: Some(body_items),
        ..
    } = &stmt_items[0].stmt_kind
    else {
        panic!()
    };
    assert!(
        matches!(&body_items[0].stmt_kind, StmtKind::Function(function_decl) if format_byte_string(&function_decl.function_name.name_text) == "readonly")
    );
    // gh9500: DNF types after `readonly`.
    parse_stmt_items("<?php class A { readonly (B&C)|A $l; private readonly (B&C)|A $n; }");
}

#[test]
fn check_label_goto_declare_static() {
    let stmt_items = parse_stmt_items(
        "<?php declare(strict_types=1); start: goto start; function f() { static $n = 0, $m; }",
    );
    assert!(matches!(
        stmt_items[0].stmt_kind,
        StmtKind::Declare {
            body_items: None,
            ..
        }
    ));
    assert!(matches!(stmt_items[1].stmt_kind, StmtKind::Label(_)));
    assert!(matches!(stmt_items[2].stmt_kind, StmtKind::Goto(_)));
}

// ---------------------------------------------------------------------------
// Errors and recovery
// ---------------------------------------------------------------------------

#[test]
fn check_error_location() {
    let parse_result =
        parse_source_with_version(b"<?php\n$a = ;\necho 1", PhpVersion::LATEST_VERSION);
    let message_items: Vec<_> = parse_result
        .error_items
        .iter()
        .map(|error_item| {
            (
                error_item.source_span.start_offset,
                error_item.error_message.as_str(),
            )
        })
        .collect();
    assert_eq!(
        message_items[0],
        (11, "syntax error: expected an expression, found ';'")
    );
    assert!(message_items[1].1.contains("expected ';'"));
}

#[test]
fn check_recovery_keeps_parsing() {
    let parse_result = parse_source_with_version(
        b"<?php f(; function ok() {} class C { public function m() { $x = ; } } echo 2;",
        PhpVersion::LATEST_VERSION,
    );
    assert!(parse_result.error_items.len() >= 2);
    let kind_items: Vec<_> = parse_result
        .source_file
        .stmt_items
        .iter()
        .map(|stmt_node| match &stmt_node.stmt_kind {
            StmtKind::Function(_) => "function",
            StmtKind::Class(_) => "class",
            StmtKind::Echo(_) => "echo",
            _ => "other",
        })
        .collect();
    assert!(
        kind_items.ends_with(&["function", "class", "echo"]),
        "{kind_items:?}"
    );
}

#[test]
fn check_deep_nesting_is_an_error_not_a_crash() {
    // Run on a thread with a small stack, so a missing depth limit shows up
    // as a crash in this test rather than passing by luck.
    let run_parser = |source_text: String| {
        std::thread::Builder::new()
            .stack_size(4 * 1024 * 1024)
            .spawn(move || {
                parse_source_with_version(source_text.as_bytes(), PhpVersion::LATEST_VERSION)
                    .error_items
            })
            .unwrap()
            .join()
            .expect("parser crashed")
    };
    let nesting_count = 20_000; // more than MAX_DEPTH
    for (open_text, close_text) in [
        ("[", "]"),
        ("(", ")"),
        ("{", "}"),
        ("!", ""),
        ("-", ""),
        ("$a = ", ""),
    ] {
        let source_text = format!(
            "<?php {}1{};",
            open_text.repeat(nesting_count),
            close_text.repeat(nesting_count)
        );
        let error_items = run_parser(source_text);
        assert!(
            error_items
                .iter()
                .any(|error_item| error_item.error_message.contains("nested too deeply")),
            "{open_text}: {error_items:?}"
        );
    }
    let source_text = format!(
        "<?php \"{}{}\";",
        "{$a[\"".repeat(nesting_count),
        "\"]}".repeat(nesting_count)
    );
    assert!(!run_parser(source_text).is_empty());
    // Up to PHP's own limit, deep nesting is accepted (php-src
    // stack_limit_013 nests 7,676 `~`), even on a 4 MiB stack.
    for nesting_count in [200, 7_676, 9_993] {
        let source_text = format!(
            "<?php $x = {}1{};",
            "[".repeat(nesting_count),
            "]".repeat(nesting_count)
        );
        assert!(
            run_parser(source_text).is_empty(),
            "{nesting_count} nested ["
        );
        let source_text = format!("<?php $x = {}1;", "~".repeat(nesting_count));
        assert!(
            run_parser(source_text).is_empty(),
            "{nesting_count} nested ~"
        );
    }
    let source_text = format!("<?php $x = {}1{};", "[".repeat(9_994), "]".repeat(9_994));
    assert!(
        !run_parser(source_text).is_empty(),
        "PHP rejects 9,994 nested ["
    );
}

#[test]
fn check_rule_found_in_php_src_test() {
    // Each of these is valid in some position but not in this one; PHP
    // rejects all of them (php-src Zend/tests).
    for source_text in [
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
        assert!(
            !collect_error_message_items(source_text).is_empty(),
            "no error for {source_text:?}"
        );
    }
    // ...while these are fine.
    for source_text in [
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
            collect_error_message_items(source_text).is_empty(),
            "unexpected error for {source_text:?}: {:?}",
            collect_error_message_items(source_text)
        );
    }
}

#[test]
fn check_every_error_has_a_message() {
    for source_text in [
        "<?php }",
        "<?php class {",
        "<?php fn(",
        "<?php \"{$a",
        "<?php match($x) {",
        "<?php $a->;",
    ] {
        let error_items = collect_error_message_items(source_text);
        assert!(!error_items.is_empty(), "no error for {source_text:?}");
    }
}
