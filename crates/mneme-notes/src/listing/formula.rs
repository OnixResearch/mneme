//! Small, deterministic expressions for view columns.
//!
//! Expressions contain at most 512 bytes, 128 tokens, 24 nested expressions
//! and 256 evaluation steps. They have no I/O or access to anything beyond
//! the current note's properties.

/// Source bytes accepted by one expression.
pub const SOURCE_LIMIT: usize = 512;
/// Tokens accepted by one expression.
pub const TOKEN_LIMIT: usize = 128;
/// Parenthesis, call and prefix nesting accepted by one expression.
pub const DEPTH_LIMIT: usize = 24;
/// Evaluator nodes visited by one expression.
pub const STEP_LIMIT: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    expression: Expr,
    work_capacity: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Expr {
    Number(String),
    Text(String),
    Boolean(bool),
    Name(String),
    Unary {
        operator: String,
        value: Box<Expr>,
    },
    Binary {
        operator: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        name: String,
        arguments: Vec<Expr>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Number(String),
    Text(String),
    Name(String),
    Operator(String),
    Left,
    Right,
    Comma,
}

enum ParseStack {
    Unary(String),
    Binary(String),
    Left {
        function: Option<String>,
        value_start: usize,
        arguments: Vec<Expr>,
    },
}

struct Parser {
    values: Vec<Expr>,
    operators: Vec<ParseStack>,
    position: usize,
    nesting: usize,
    unary_depth: usize,
    is_value_expected: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Number(f64),
    Text(String),
    Boolean(bool),
    Missing,
}

enum EvalWork<'a> {
    Evaluate(&'a Expr),
    Unary(&'a str),
    BinaryLeft {
        operator: &'a str,
        right: &'a Expr,
    },
    BinaryRight {
        operator: &'a str,
        left: Value,
    },
    IfCondition {
        when_true: &'a Expr,
        when_false: &'a Expr,
    },
    PropertyName,
    Function {
        name: &'a str,
        arguments: usize,
    },
}
struct EvalState<'a> {
    work: Vec<EvalWork<'a>>,
    values: Vec<Value>,
    steps: usize,
}

/// Parse one bounded expression. Property names may be identifiers or may be
/// read explicitly with `prop("name with spaces")`.
pub fn compile(source: &str) -> Result<Program, String> {
    if source.len() > SOURCE_LIMIT {
        return Err(format!(
            "an expression can contain at most {SOURCE_LIMIT} bytes"
        ));
    }
    let tokens = tokens(source)?;
    let work_capacity = tokens.len().saturating_mul(2);
    Ok(Program {
        expression: parse_tokens(&tokens)?,
        work_capacity,
    })
}

/// Evaluate a compiled expression using one note's property values.
pub fn evaluate(
    program: &Program,
    properties: &[crate::vault::properties::Property],
) -> Result<String, String> {
    let mut state = EvalState {
        work: Vec::with_capacity(program.work_capacity),
        values: Vec::with_capacity(TOKEN_LIMIT),
        steps: 0,
    };
    state.work.push(EvalWork::Evaluate(&program.expression));
    while let Some(task) = state.work.pop() {
        state = evaluate_task(task, properties, state)?;
    }
    if state.values.len() != 1 {
        return Err("formula evaluation did not produce one value".to_owned());
    }
    state
        .values
        .pop()
        .map(|value| display(&value))
        .ok_or_else(|| "formula evaluation did not produce one value".to_owned())
}

fn evaluate_task<'a>(
    task: EvalWork<'a>,
    properties: &[crate::vault::properties::Property],
    state: EvalState<'a>,
) -> Result<EvalState<'a>, String> {
    match task {
        EvalWork::Evaluate(expression) => evaluate_expression(expression, properties, state),
        EvalWork::Unary(operator) => evaluate_unary(operator, state),
        EvalWork::BinaryLeft { operator, right } => evaluate_binary_left(operator, right, state),
        EvalWork::BinaryRight { operator, left } => evaluate_binary_right(operator, left, state),
        EvalWork::IfCondition {
            when_true,
            when_false,
        } => evaluate_condition(when_true, when_false, state),
        EvalWork::PropertyName => evaluate_property_name(properties, state),
        EvalWork::Function { name, arguments } => evaluate_function(name, arguments, state),
    }
}

fn evaluate_expression<'a>(
    expression: &'a Expr,
    properties: &[crate::vault::properties::Property],
    mut state: EvalState<'a>,
) -> Result<EvalState<'a>, String> {
    state.steps = state.steps.saturating_add(1);
    if state.steps > STEP_LIMIT {
        return Err(format!("formula evaluation exceeds {STEP_LIMIT} steps"));
    }
    match expression {
        Expr::Number(number) => state.values.push(Value::Number(
            number
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())
                .ok_or_else(|| "a numeric literal is not finite".to_owned())?,
        )),
        Expr::Text(text) => state.values.push(Value::Text(text.clone())),
        Expr::Boolean(value) => state.values.push(Value::Boolean(*value)),
        Expr::Name(name) => state.values.push(property_value(properties, name)),
        Expr::Unary { .. } | Expr::Binary { .. } | Expr::Call { .. } => {
            state.work = schedule(expression, state.work)?;
        }
    }
    Ok(state)
}

fn evaluate_unary<'a>(
    operator: &'a str,
    mut state: EvalState<'a>,
) -> Result<EvalState<'a>, String> {
    let Some(value) = state.values.pop() else {
        return Err("a unary expression has no value".to_owned());
    };
    state.values.push(apply_unary(operator, value)?);
    Ok(state)
}

fn evaluate_binary_left<'a>(
    operator: &'a str,
    right: &'a Expr,
    mut state: EvalState<'a>,
) -> Result<EvalState<'a>, String> {
    let Some(left) = state.values.pop() else {
        return Err("a binary expression has no left value".to_owned());
    };
    if operator == "&&" && !truthy(&left) {
        state.values.push(Value::Boolean(false));
    } else if operator == "||" && truthy(&left) {
        state.values.push(Value::Boolean(true));
    } else {
        state.work.push(EvalWork::BinaryRight { operator, left });
        state.work.push(EvalWork::Evaluate(right));
    }
    Ok(state)
}

fn evaluate_binary_right<'a>(
    operator: &'a str,
    left: Value,
    mut state: EvalState<'a>,
) -> Result<EvalState<'a>, String> {
    let Some(right) = state.values.pop() else {
        return Err("a binary expression has no right value".to_owned());
    };
    state.values.push(apply_binary(operator, left, right)?);
    Ok(state)
}

fn evaluate_condition<'a>(
    when_true: &'a Expr,
    when_false: &'a Expr,
    mut state: EvalState<'a>,
) -> Result<EvalState<'a>, String> {
    let Some(condition) = state.values.pop() else {
        return Err("if() has no condition value".to_owned());
    };
    state.work.push(EvalWork::Evaluate(if truthy(&condition) {
        when_true
    } else {
        when_false
    }));
    Ok(state)
}

fn evaluate_property_name<'a>(
    properties: &[crate::vault::properties::Property],
    mut state: EvalState<'a>,
) -> Result<EvalState<'a>, String> {
    let Some(Value::Text(name)) = state.values.pop() else {
        return Err("prop() needs a text property name".to_owned());
    };
    state.values.push(property_value(properties, &name));
    Ok(state)
}

fn evaluate_function<'a>(
    name: &'a str,
    arguments: usize,
    mut state: EvalState<'a>,
) -> Result<EvalState<'a>, String> {
    let Some(start) = state.values.len().checked_sub(arguments) else {
        return Err("a formula function has incomplete arguments".to_owned());
    };
    let value = apply_call(name, &state.values[start..])?;
    state.values.truncate(start);
    state.values.push(value);
    Ok(state)
}

fn schedule<'a>(
    expression: &'a Expr,
    mut work: Vec<EvalWork<'a>>,
) -> Result<Vec<EvalWork<'a>>, String> {
    match expression {
        Expr::Unary { operator, value } => {
            work.push(EvalWork::Unary(operator));
            work.push(EvalWork::Evaluate(value));
        }
        Expr::Binary {
            operator,
            left,
            right,
        } => {
            work.push(EvalWork::BinaryLeft { operator, right });
            work.push(EvalWork::Evaluate(left));
        }
        Expr::Call { name, arguments } if name == "if" => {
            expect_arity(name, arguments, 3, Some(3))?;
            work.push(EvalWork::IfCondition {
                when_true: &arguments[1],
                when_false: &arguments[2],
            });
            work.push(EvalWork::Evaluate(&arguments[0]));
        }
        Expr::Call { name, arguments } if name == "prop" || name == "value" => {
            expect_arity(name, arguments, 1, Some(1))?;
            work.push(EvalWork::PropertyName);
            work.push(EvalWork::Evaluate(&arguments[0]));
        }
        Expr::Call { name, arguments } => {
            work.push(EvalWork::Function {
                name,
                arguments: arguments.len(),
            });
            for argument in arguments.iter().rev() {
                work.push(EvalWork::Evaluate(argument));
            }
        }
        Expr::Number(_) | Expr::Text(_) | Expr::Boolean(_) | Expr::Name(_) => {
            return Err("a formula value was scheduled as an operation".to_owned());
        }
    }
    Ok(work)
}

fn tokens(source: &str) -> Result<Vec<Token>, String> {
    let mut cursor = 0usize;
    let mut tokens = Vec::with_capacity(source.len().min(TOKEN_LIMIT));
    while cursor < source.len() {
        let byte = source.as_bytes()[cursor];
        if byte.is_ascii_whitespace() {
            cursor = cursor.saturating_add(1);
            continue;
        }
        let (token, end) = token_at(source, cursor)?;
        tokens.push(token);
        cursor = end;
        if tokens.len() > TOKEN_LIMIT {
            return Err(format!(
                "an expression can contain at most {TOKEN_LIMIT} tokens"
            ));
        }
    }
    if tokens.is_empty() {
        return Err("an expression cannot be empty".to_owned());
    }
    Ok(tokens)
}

fn token_at(source: &str, cursor: usize) -> Result<(Token, usize), String> {
    let byte = source.as_bytes()[cursor];
    if byte.is_ascii_digit()
        || byte == b'.'
            && source
                .as_bytes()
                .get(cursor.saturating_add(1))
                .is_some_and(u8::is_ascii_digit)
    {
        number_token(source, cursor)
    } else if matches!(byte, b'"' | b'\'') {
        string_token(source, cursor)
    } else if byte.is_ascii_alphabetic() || byte == b'_' {
        name_token(source, cursor)
    } else {
        operator_token(source, cursor)
    }
}

fn number_token(source: &str, start: usize) -> Result<(Token, usize), String> {
    let bytes = source.as_bytes();
    let mut end = start;
    while bytes.get(end).is_some_and(|byte| {
        byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-')
    }) {
        if matches!(bytes[end], b'+' | b'-')
            && end > start
            && !matches!(bytes[end.saturating_sub(1)], b'e' | b'E')
        {
            break;
        }
        end = end.saturating_add(1);
    }
    let text = source
        .get(start..end)
        .ok_or_else(|| "invalid number boundary".to_owned())?;
    text.parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("`{text}` is not a finite number"))?;
    Ok((Token::Number(text.to_owned()), end))
}

fn string_token(source: &str, start: usize) -> Result<(Token, usize), String> {
    let bytes = source.as_bytes();
    let quote = bytes[start];
    let mut cursor = start.saturating_add(1);
    let mut text = String::new();
    while cursor < bytes.len() {
        match bytes[cursor] {
            current if current == quote => {
                return Ok((Token::Text(text), cursor.saturating_add(1)));
            }
            b'\\' => {
                cursor = cursor.saturating_add(1);
                let Some(escaped) = bytes.get(cursor).copied() else {
                    return Err("a string ends after an escape".to_owned());
                };
                match escaped {
                    b'\\' => text.push('\\'),
                    b'"' => text.push('"'),
                    b'\'' => text.push('\''),
                    b'n' => text.push('\n'),
                    b't' => text.push('\t'),
                    _ => return Err("unsupported string escape".to_owned()),
                }
                cursor = cursor.saturating_add(1);
            }
            _ => {
                let remaining = source
                    .get(cursor..)
                    .ok_or_else(|| "invalid string boundary".to_owned())?;
                let Some(character) = remaining.chars().next() else {
                    return Err("a string is not valid UTF-8".to_owned());
                };
                text.push(character);
                cursor = cursor.saturating_add(character.len_utf8());
            }
        }
    }
    Err("a quoted string is not closed".to_owned())
}

fn name_token(source: &str, start: usize) -> Result<(Token, usize), String> {
    let mut end = start;
    while source
        .as_bytes()
        .get(end)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        end = end.saturating_add(1);
    }
    source
        .get(start..end)
        .map(|name| (Token::Name(name.to_owned()), end))
        .ok_or_else(|| "invalid name boundary".to_owned())
}

fn operator_token(source: &str, start: usize) -> Result<(Token, usize), String> {
    let bytes = source.as_bytes();
    let pair = bytes.get(start..start.saturating_add(2));
    let operator = match pair {
        Some(b"==") => Some("=="),
        Some(b"!=") => Some("!="),
        Some(b"<=") => Some("<="),
        Some(b">=") => Some(">="),
        Some(b"&&") => Some("&&"),
        Some(b"||") => Some("||"),
        _ => None,
    };
    if let Some(operator) = operator {
        return Ok((
            Token::Operator(operator.to_owned()),
            start.saturating_add(2),
        ));
    }
    let byte = bytes[start];
    let token = match byte {
        b'+' | b'-' | b'*' | b'/' | b'%' | b'!' | b'<' | b'>' => {
            Token::Operator(char::from(byte).to_string())
        }
        b'(' => Token::Left,
        b')' => Token::Right,
        b',' => Token::Comma,
        b'=' => return Err("use == to compare values".to_owned()),
        _ => return Err("unexpected character in expression".to_owned()),
    };
    Ok((token, start.saturating_add(1)))
}

fn parse_tokens(tokens: &[Token]) -> Result<Expr, String> {
    let mut parser = Parser {
        values: Vec::with_capacity(tokens.len()),
        operators: Vec::with_capacity(tokens.len()),
        position: 0,
        nesting: 0,
        unary_depth: 0,
        is_value_expected: true,
    };
    while parser.position < tokens.len() {
        parser = consume_token(parser, tokens)?;
    }
    finish_parser(parser)
}

fn consume_token(parser: Parser, tokens: &[Token]) -> Result<Parser, String> {
    let Some(token) = tokens.get(parser.position) else {
        return Err("an expression ends before a value".to_owned());
    };
    match token {
        Token::Number(value) => push_value(parser, Expr::Number(value.clone())),
        Token::Text(value) => push_value(parser, Expr::Text(value.clone())),
        Token::Name(value) => consume_name(parser, tokens, value),
        Token::Operator(operator) => consume_operator(parser, operator),
        Token::Left => open_group(parser, None),
        Token::Right => close_group(parser),
        Token::Comma => separate_argument(parser),
    }
}

fn push_value(mut parser: Parser, value: Expr) -> Result<Parser, String> {
    if !parser.is_value_expected {
        return Err("expected an operator between expression values".to_owned());
    }
    parser.values.push(value);
    parser.is_value_expected = false;
    parser.unary_depth = 0;
    parser.position = parser.position.saturating_add(1);
    Ok(parser)
}

fn consume_name(mut parser: Parser, tokens: &[Token], name: &str) -> Result<Parser, String> {
    if !parser.is_value_expected {
        return Err("expected an operator between expression values".to_owned());
    }
    if name == "true" || name == "false" {
        return push_value(parser, Expr::Boolean(name == "true"));
    }
    if matches!(
        tokens.get(parser.position.saturating_add(1)),
        Some(Token::Left)
    ) {
        parser.position = parser.position.saturating_add(1);
        open_group(parser, Some(name.to_ascii_lowercase()))
    } else {
        push_value(parser, Expr::Name(name.to_owned()))
    }
}

fn consume_operator(mut parser: Parser, operator: &str) -> Result<Parser, String> {
    if parser.is_value_expected {
        if !matches!(operator, "-" | "+" | "!") {
            return Err("expected a value in the expression".to_owned());
        }
        parser.unary_depth = parser.unary_depth.saturating_add(1);
        if parser.unary_depth > DEPTH_LIMIT {
            return Err(format!("expression nesting exceeds {DEPTH_LIMIT}"));
        }
        parser
            .operators
            .push(ParseStack::Unary(operator.to_owned()));
        parser.position = parser.position.saturating_add(1);
        return Ok(parser);
    }
    push_binary(parser, operator)
}

fn push_binary(mut parser: Parser, operator: &str) -> Result<Parser, String> {
    let Some(binding) = binding(operator) else {
        return Err("expected a binary operator in the expression".to_owned());
    };
    while let Some(top) = parser.operators.last() {
        let Some(top_binding) = stack_binding(top) else {
            break;
        };
        if top_binding < binding {
            break;
        }
        parser = reduce_top(parser)?;
    }
    parser
        .operators
        .push(ParseStack::Binary(operator.to_owned()));
    parser.is_value_expected = true;
    parser.position = parser.position.saturating_add(1);
    Ok(parser)
}

fn stack_binding(operator: &ParseStack) -> Option<u8> {
    match operator {
        ParseStack::Unary(_) => Some(7),
        ParseStack::Binary(operator) => binding(operator),
        ParseStack::Left { .. } => None,
    }
}

fn open_group(mut parser: Parser, function: Option<String>) -> Result<Parser, String> {
    if !parser.is_value_expected {
        return Err("expected an operator before a parenthesis".to_owned());
    }
    parser.nesting = parser.nesting.saturating_add(1);
    if parser.nesting > DEPTH_LIMIT {
        return Err(format!("expression nesting exceeds {DEPTH_LIMIT}"));
    }
    let argument_capacity = if function.is_some() { TOKEN_LIMIT } else { 0 };
    let arguments = Vec::with_capacity(argument_capacity);
    parser.operators.push(ParseStack::Left {
        function,
        value_start: parser.values.len(),
        arguments,
    });
    parser.position = parser.position.saturating_add(1);
    Ok(parser)
}

fn separate_argument(mut parser: Parser) -> Result<Parser, String> {
    if parser.is_value_expected {
        return Err("expected a value before the function argument comma".to_owned());
    }
    parser = reduce_until_left(parser)?;
    let Some(ParseStack::Left {
        function: Some(function),
        value_start,
        mut arguments,
    }) = parser.operators.pop()
    else {
        return Err("a comma is only valid between function arguments".to_owned());
    };
    if parser.values.len() != value_start.saturating_add(1) {
        return Err("a function argument is incomplete".to_owned());
    }
    let Some(argument) = parser.values.pop() else {
        return Err("a function argument is missing".to_owned());
    };
    arguments.push(argument);
    parser.operators.push(ParseStack::Left {
        function: Some(function),
        value_start,
        arguments,
    });
    parser.is_value_expected = true;
    parser.position = parser.position.saturating_add(1);
    Ok(parser)
}

fn close_group(mut parser: Parser) -> Result<Parser, String> {
    let is_empty_function = matches!(
        parser.operators.last(),
        Some(ParseStack::Left {
            function: Some(_),
            value_start,
            arguments,
        }) if arguments.is_empty() && parser.values.len() == *value_start
    );
    if parser.is_value_expected && !is_empty_function {
        return Err("expected a value before the closing )".to_owned());
    }
    parser = reduce_until_left(parser)?;
    let Some(ParseStack::Left {
        function,
        value_start,
        mut arguments,
    }) = parser.operators.pop()
    else {
        return Err("a closing ) has no matching opening (".to_owned());
    };
    if parser.nesting == 0 {
        return Err("a closing ) has no matching opening (".to_owned());
    }
    parser.nesting = parser.nesting.saturating_sub(1);
    if let Some(name) = function {
        if parser.is_value_expected {
            if !arguments.is_empty() || parser.values.len() != value_start {
                return Err("a function call has a trailing comma".to_owned());
            }
        } else {
            if parser.values.len() != value_start.saturating_add(1) {
                return Err("a function argument is incomplete".to_owned());
            }
            let Some(argument) = parser.values.pop() else {
                return Err("a function argument is missing".to_owned());
            };
            arguments.push(argument);
        }
        parser.values.push(Expr::Call { name, arguments });
    } else if parser.is_value_expected || parser.values.len() != value_start.saturating_add(1) {
        return Err("a parenthesized expression is empty or incomplete".to_owned());
    }
    parser.is_value_expected = false;
    parser.unary_depth = 0;
    parser.position = parser.position.saturating_add(1);
    Ok(parser)
}

fn reduce_until_left(mut parser: Parser) -> Result<Parser, String> {
    loop {
        match parser.operators.last() {
            Some(ParseStack::Left { .. }) => return Ok(parser),
            Some(ParseStack::Unary(_) | ParseStack::Binary(_)) => {
                parser = reduce_top(parser)?;
            }
            None => return Err("a parenthesis has no matching opening (".to_owned()),
        }
    }
}

fn reduce_top(mut parser: Parser) -> Result<Parser, String> {
    match parser.operators.pop() {
        Some(ParseStack::Unary(operator)) => {
            let Some(value) = parser.values.pop() else {
                return Err("a unary operator is missing its value".to_owned());
            };
            parser.values.push(Expr::Unary {
                operator,
                value: Box::new(value),
            });
        }
        Some(ParseStack::Binary(operator)) => {
            let Some(right) = parser.values.pop() else {
                return Err("a binary operator is missing its right value".to_owned());
            };
            let Some(left) = parser.values.pop() else {
                return Err("a binary operator is missing its left value".to_owned());
            };
            parser.values.push(Expr::Binary {
                operator,
                left: Box::new(left),
                right: Box::new(right),
            });
        }
        Some(ParseStack::Left { .. }) | None => {
            return Err("a parenthesized expression is incomplete".to_owned());
        }
    }
    Ok(parser)
}

fn finish_parser(mut parser: Parser) -> Result<Expr, String> {
    if parser.is_value_expected {
        return Err("an expression ends before a value".to_owned());
    }
    while !parser.operators.is_empty() {
        if matches!(parser.operators.last(), Some(ParseStack::Left { .. })) {
            return Err("a parenthesized expression is missing )".to_owned());
        }
        parser = reduce_top(parser)?;
    }
    if parser.values.len() != 1 {
        return Err("unexpected text after the expression".to_owned());
    }
    parser
        .values
        .pop()
        .ok_or_else(|| "an expression ends before a value".to_owned())
}

fn binding(operator: &str) -> Option<u8> {
    match operator {
        "||" => Some(1),
        "&&" => Some(2),
        "==" | "!=" => Some(3),
        "<" | "<=" | ">" | ">=" => Some(4),
        "+" | "-" => Some(5),
        "*" | "/" | "%" => Some(6),
        "!" => None,
        other => {
            let _ = other;
            None
        }
    }
}

fn apply_unary(operator: &str, value: Value) -> Result<Value, String> {
    let result = match operator {
        "-" => Value::Number(-number(&value)?),
        "+" => Value::Number(number(&value)?),
        "!" => Value::Boolean(!truthy(&value)),
        _ => return Err("unsupported unary operator".to_owned()),
    };
    finite(result)
}

fn apply_binary(operator: &str, left: Value, right: Value) -> Result<Value, String> {
    let result = match operator {
        "+" => match (&left, &right) {
            (Value::Text(_), _) | (_, Value::Text(_)) => {
                Value::Text(format!("{}{}", display(&left), display(&right)))
            }
            _ => Value::Number(number(&left)? + number(&right)?),
        },
        "-" => Value::Number(number(&left)? - number(&right)?),
        "*" => Value::Number(number(&left)? * number(&right)?),
        "/" => {
            let divisor = number(&right)?;
            if divisor == 0.0 {
                return Err("division by zero".to_owned());
            }
            Value::Number(number(&left)? / divisor)
        }
        "%" => {
            let divisor = number(&right)?;
            if divisor == 0.0 {
                return Err("remainder by zero".to_owned());
            }
            Value::Number(number(&left)? % divisor)
        }
        "==" => Value::Boolean(equal(&left, &right)),
        "!=" => Value::Boolean(!equal(&left, &right)),
        "<" | "<=" | ">" | ">=" => Value::Boolean(compare(&left, &right, operator)?),
        "&&" => Value::Boolean(truthy(&right)),
        "||" => Value::Boolean(truthy(&right)),
        _ => return Err("unsupported binary operator".to_owned()),
    };
    finite(result)
}

fn apply_call(name: &str, values: &[Value]) -> Result<Value, String> {
    let result = match name {
        "concat" if !values.is_empty() => {
            Value::Text(values.iter().map(display).collect::<String>())
        }
        "lower" if values.len() == 1 => Value::Text(display(&values[0]).to_lowercase()),
        "upper" if values.len() == 1 => Value::Text(display(&values[0]).to_uppercase()),
        "length" if values.len() == 1 => Value::Number(display(&values[0]).chars().count() as f64),
        "contains" if values.len() == 2 => {
            Value::Boolean(display(&values[0]).contains(&display(&values[1])))
        }
        "abs" if values.len() == 1 => Value::Number(number(&values[0])?.abs()),
        "round" if values.len() == 1 => Value::Number(number(&values[0])?.round()),
        "min" if !values.is_empty() => Value::Number(extreme(values, true)?),
        "max" if !values.is_empty() => Value::Number(extreme(values, false)?),
        "date_diff" if values.len() == 2 => {
            let start = date_days(&display(&values[0]))?;
            let end = date_days(&display(&values[1]))?;
            Value::Number(end.saturating_sub(start) as f64)
        }
        "concat" | "lower" | "upper" | "length" | "contains" | "abs" | "round" | "min" | "max"
        | "date_diff" => {
            return Err(format!("{name}() has the wrong number of arguments"));
        }
        _ => return Err(format!("unknown formula function `{name}`")),
    };
    finite(result)
}

fn extreme(values: &[Value], is_minimum: bool) -> Result<f64, String> {
    let Some(first) = values.first() else {
        return Err("an extremum needs at least one value".to_owned());
    };
    values
        .iter()
        .skip(1)
        .try_fold(number(first)?, |best, value| {
            let next = number(value)?;
            Ok(if is_minimum {
                best.min(next)
            } else {
                best.max(next)
            })
        })
}

fn expect_arity(
    name: &str,
    arguments: &[Expr],
    minimum: usize,
    maximum: Option<usize>,
) -> Result<(), String> {
    if arguments.len() < minimum || maximum.is_some_and(|limit| arguments.len() > limit) {
        return Err(format!("{name}() has the wrong number of arguments"));
    }
    Ok(())
}

fn property_value(properties: &[crate::vault::properties::Property], name: &str) -> Value {
    let Some(property) = crate::vault::properties::value_of(properties, name) else {
        return Value::Missing;
    };
    if property.value == "true" {
        Value::Boolean(true)
    } else if property.value == "false" {
        Value::Boolean(false)
    } else if let Some(number) = property
        .value
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
    {
        Value::Number(number)
    } else {
        Value::Text(property.value.clone())
    }
}

fn number(value: &Value) -> Result<f64, String> {
    match value {
        Value::Number(number) => Ok(*number),
        Value::Text(text) => text
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .ok_or_else(|| format!("`{text}` is not a number")),
        Value::Boolean(_) => Err("a boolean is not a number".to_owned()),
        Value::Missing => Err("a property used by the formula is missing".to_owned()),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Number(number) => *number != 0.0,
        Value::Text(text) => !text.is_empty(),
        Value::Boolean(value) => *value,
        Value::Missing => false,
    }
}

fn equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => left == right,
        (Value::Text(left), Value::Text(right)) => left == right,
        (Value::Boolean(left), Value::Boolean(right)) => left == right,
        (Value::Missing, Value::Missing) => true,
        _ => false,
    }
}

fn compare(left: &Value, right: &Value, operator: &str) -> Result<bool, String> {
    let ordering = match (left, right) {
        (Value::Number(left), Value::Number(right)) => left.total_cmp(right),
        (Value::Text(left), Value::Text(right)) => left.cmp(right),
        (Value::Missing, _) | (_, Value::Missing) => {
            return Err("a compared property is missing".to_owned());
        }
        _ => return Err("comparison values must have the same type".to_owned()),
    };
    Ok(match operator {
        "<" => ordering.is_lt(),
        "<=" => !ordering.is_gt(),
        ">" => ordering.is_gt(),
        ">=" => !ordering.is_lt(),
        _ => false,
    })
}

fn finite(value: Value) -> Result<Value, String> {
    match value {
        Value::Number(number) if !number.is_finite() => {
            Err("formula arithmetic produced a non-finite number".to_owned())
        }
        _ => Ok(value),
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::Number(number) => number.to_string(),
        Value::Text(text) => text.clone(),
        Value::Boolean(value) => value.to_string(),
        Value::Missing => String::new(),
    }
}

fn date_days(value: &str) -> Result<i64, String> {
    if crate::vault::properties::validate(value, crate::vault::properties::Kind::Date).is_err() {
        return Err("date_diff() needs YYYY-MM-DD values".to_owned());
    }
    let year = value.get(..4).and_then(|part| part.parse::<i64>().ok());
    let month = value.get(5..7).and_then(|part| part.parse::<i64>().ok());
    let day = value.get(8..10).and_then(|part| part.parse::<i64>().ok());
    let (Some(mut year), Some(month), Some(day)) = (year, month, day) else {
        return Err("date_diff() needs YYYY-MM-DD values".to_owned());
    };
    year -= i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Ok(era * 146_097 + day_of_era)
}

#[cfg(test)]
mod tests {
    fn properties() -> Vec<crate::vault::properties::Property> {
        vec![
            crate::vault::properties::Property {
                name: "hours".to_owned(),
                value: "3".to_owned(),
                kind: crate::vault::properties::Kind::Number,
            },
            crate::vault::properties::Property {
                name: "rate".to_owned(),
                value: "2.5".to_owned(),
                kind: crate::vault::properties::Kind::Number,
            },
            crate::vault::properties::Property {
                name: "status".to_owned(),
                value: "Doing".to_owned(),
                kind: crate::vault::properties::Kind::Text,
            },
            crate::vault::properties::Property {
                name: "due".to_owned(),
                value: "2026-05-17".to_owned(),
                kind: crate::vault::properties::Kind::Date,
            },
        ]
    }

    #[test]
    fn arithmetic_comparison_branching_and_property_functions_are_bounded() {
        let expressions = [
            ("hours * rate + 1", "8.5"),
            (
                "if(status == \"Doing\", concat(upper(status), \"!\"), \"no\")",
                "DOING!",
            ),
            ("date_diff(due, \"2026-05-20\")", "3"),
            ("length(lower(status))", "5"),
            ("hours >= 3 && rate < 3", "true"),
        ];
        for (source, expected) in expressions {
            let program = super::compile(source).expect("compile");
            assert_eq!(
                super::evaluate(&program, &properties()).as_deref(),
                Ok(expected)
            );
        }
    }

    #[test]
    fn malformed_and_over_budget_expressions_are_refused() {
        assert!(super::compile("1 = 2").is_err());
        assert!(
            super::compile("sum(1)").is_ok(),
            "unknown functions fail during evaluation"
        );
        let program = super::compile("missing + 1").expect("compile");
        assert!(super::evaluate(&program, &properties()).is_err());
        assert!(super::compile(&"1+".repeat(super::TOKEN_LIMIT)).is_err());
        assert!(
            super::compile(
                &("(".repeat(super::DEPTH_LIMIT + 2) + "1" + &")".repeat(super::DEPTH_LIMIT + 2))
            )
            .is_err()
        );
    }
}
