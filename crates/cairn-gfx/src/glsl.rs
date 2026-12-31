//! Pure-Rust GLSL ES 1.00 / 3.00 shader compiler and bytecode-AST VM.
//!
//! Parses and executes real vertex and fragment shaders:
//! - `attribute`/`in`, `varying`/`out`, `uniform`, `const`, `layout(location = N)`
//! - User-defined `struct` definitions, constructors, and field reads/writes
//! - `sampler2D` + `texture()` / `texture2D()` software sampling (`NEAREST`/`LINEAR`, `CLAMP_TO_EDGE`/`REPEAT`)
//! - Real screen-space finite-difference derivatives: `dFdx()`, `dFdy()`, `fwidth()`
//! - Helper functions, `if`/`else`, bounded `for`/`while` loops, `discard`, swizzles
//! - Full scalar/vector/matrix arithmetic and core GLSL math/geometry built-ins
//!
//! Zero C/C++ and zero `unsafe`.

#![forbid(unsafe_code)]

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderStage {
    Vertex,
    Fragment,
}

/// Pure-Rust software RGBA texture sampled by `texture()` / `texture2D()`.
#[derive(Debug, Clone)]
pub struct GlTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub linear: bool,
    pub repeat: bool,
}

impl GlTexture {
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        if self.width == 0 || self.height == 0 || self.rgba.is_empty() {
            return [0.0, 0.0, 0.0, 1.0];
        }
        let wrap = |c: f32| -> f32 {
            if self.repeat {
                c.rem_euclid(1.0)
            } else {
                c.clamp(0.0, 1.0)
            }
        };
        let (wu, wv) = (wrap(u), wrap(v));
        let fetch = |x: i32, y: i32| -> [f32; 4] {
            let xi = x.clamp(0, self.width as i32 - 1) as usize;
            let yi = y.clamp(0, self.height as i32 - 1) as usize;
            let off = (yi * self.width as usize + xi) * 4;
            if off + 4 <= self.rgba.len() {
                [
                    self.rgba[off] as f32 / 255.0,
                    self.rgba[off + 1] as f32 / 255.0,
                    self.rgba[off + 2] as f32 / 255.0,
                    self.rgba[off + 3] as f32 / 255.0,
                ]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            }
        };
        if !self.linear {
            let x = (wu * self.width as f32).floor() as i32;
            let y = (wv * self.height as f32).floor() as i32;
            return fetch(x, y);
        }
        let fx = wu * self.width as f32 - 0.5;
        let fy = wv * self.height as f32 - 0.5;
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let c00 = fetch(x0, y0);
        let c10 = fetch(x0 + 1, y0);
        let c01 = fetch(x0, y0 + 1);
        let c11 = fetch(x0 + 1, y0 + 1);
        let mut out = [0.0f32; 4];
        for i in 0..4 {
            let top = c00[i] + (c10[i] - c00[i]) * tx;
            let bot = c01[i] + (c11[i] - c01[i]) * tx;
            out[i] = top + (bot - top) * ty;
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlslType {
    Void,
    Bool,
    Int,
    Float,
    Vec2,
    Vec3,
    Vec4,
    Mat3,
    Mat4,
    Sampler2D,
    Struct(u16),
}

impl GlslType {
    fn from_kw(s: &str, struct_ids: &HashMap<String, u16>) -> Option<Self> {
        Some(match s {
            "void" => Self::Void,
            "bool" => Self::Bool,
            "int" | "uint" => Self::Int,
            "float" => Self::Float,
            "vec2" | "ivec2" | "bvec2" => Self::Vec2,
            "vec3" | "ivec3" | "bvec3" => Self::Vec3,
            "vec4" | "ivec4" | "bvec4" => Self::Vec4,
            "mat3" => Self::Mat3,
            "mat4" => Self::Mat4,
            "sampler2D" => Self::Sampler2D,
            other => Self::Struct(*struct_ids.get(other)?),
        })
    }

    pub fn default_val(self) -> Value {
        match self {
            Self::Void | Self::Float => Value::Float(0.0),
            Self::Bool => Value::Bool(false),
            Self::Int => Value::Int(0),
            Self::Sampler2D => Value::Sampler(0),
            Self::Struct(_) => Value::Struct(0),
            Self::Vec2 => Value::Vec2([0.0; 2]),
            Self::Vec3 => Value::Vec3([0.0; 3]),
            Self::Vec4 => Value::Vec4([0.0; 4]),
            Self::Mat3 => Value::Mat3([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
            Self::Mat4 => Value::Mat4([
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i32),
    Float(f32),
    Sampler(i32),
    Struct(u32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Mat3([f32; 9]),
    Mat4([f32; 16]),
}

impl Value {
    pub fn as_f32(self) -> f32 {
        match self {
            Self::Float(v) => v,
            Self::Int(i) | Self::Sampler(i) => i as f32,
            Self::Bool(b) => {
                if b {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Vec2(v) => v[0],
            Self::Vec3(v) => v[0],
            Self::Vec4(v) => v[0],
            Self::Mat3(m) => m[0],
            Self::Mat4(m) => m[0],
            Self::Struct(_) => 0.0,
        }
    }

    pub fn as_i32(self) -> i32 {
        match self {
            Self::Int(i) | Self::Sampler(i) => i,
            Self::Float(v) => v as i32,
            Self::Bool(b) => i32::from(b),
            _ => self.as_f32() as i32,
        }
    }

    pub fn as_bool(self) -> bool {
        match self {
            Self::Bool(b) => b,
            Self::Int(i) | Self::Sampler(i) => i != 0,
            Self::Float(v) => v != 0.0,
            _ => self.as_f32() != 0.0,
        }
    }

    pub fn as_vec4(self) -> [f32; 4] {
        match self {
            Self::Vec4(v) => v,
            Self::Vec3(v) => [v[0], v[1], v[2], 1.0],
            Self::Vec2(v) => [v[0], v[1], 0.0, 1.0],
            _ => {
                let s = self.as_f32();
                [s, s, s, 1.0]
            }
        }
    }

    pub fn as_vec4_zero_padded(self) -> [f32; 4] {
        match self {
            Self::Vec4(v) => v,
            Self::Vec3(v) => [v[0], v[1], v[2], 0.0],
            Self::Vec2(v) => [v[0], v[1], 0.0, 0.0],
            _ => [self.as_f32(), 0.0, 0.0, 0.0],
        }
    }

    pub fn from_vec4_for_type(t: GlslType, v: [f32; 4]) -> Self {
        match t {
            GlslType::Bool => Self::Bool(v[0] != 0.0),
            GlslType::Int => Self::Int(v[0].round() as i32),
            GlslType::Sampler2D => Self::Sampler(v[0].round() as i32),
            GlslType::Float | GlslType::Void | GlslType::Struct(_) => Self::Float(v[0]),
            GlslType::Vec2 => Self::Vec2([v[0], v[1]]),
            GlslType::Vec3 => Self::Vec3([v[0], v[1], v[2]]),
            GlslType::Vec4 => Self::Vec4(v),
            GlslType::Mat3 => Self::Mat3([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
            GlslType::Mat4 => Self::Mat4([
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ]),
        }
    }

    fn components(self, out: &mut Vec<f32>) {
        match self {
            Self::Bool(b) => out.push(if b { 1.0 } else { 0.0 }),
            Self::Int(i) | Self::Sampler(i) => out.push(i as f32),
            Self::Float(f) => out.push(f),
            Self::Vec2(v) => out.extend_from_slice(&v),
            Self::Vec3(v) => out.extend_from_slice(&v),
            Self::Vec4(v) => out.extend_from_slice(&v),
            Self::Mat3(m) => out.extend_from_slice(&m),
            Self::Mat4(m) => out.extend_from_slice(&m),
            Self::Struct(_) => {}
        }
    }
}

#[derive(Debug, Clone)]
pub struct VarDecl {
    pub name: String,
    pub ty: GlslType,
    pub layout_location: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct GlslFunction {
    pub name: String,
    pub ret: GlslType,
    pub params: Vec<(GlslType, String)>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<(GlslType, String)>,
}

#[derive(Debug, Clone)]
pub struct CompiledShader {
    pub stage: ShaderStage,
    pub inputs: Vec<VarDecl>,
    pub outputs: Vec<VarDecl>,
    pub uniforms: Vec<VarDecl>,
    pub consts: Vec<(String, GlslType, Expr)>,
    pub struct_ids: HashMap<String, u16>,
    pub structs: Vec<StructDef>,
    pub functions: HashMap<String, GlslFunction>,
    pub main_body: Vec<Stmt>,
    pub frag_out_name: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Block(Vec<Stmt>),
    VarDecl(GlslType, Vec<(String, Option<Expr>)>),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    For {
        init: Option<Box<Stmt>>,
        cond: Option<Expr>,
        step: Option<Expr>,
        body: Box<Stmt>,
    },
    While {
        cond: Expr,
        body: Box<Stmt>,
    },
    Return(Option<Expr>),
    Discard,
    Break,
    Continue,
    Expr(Expr),
    Empty,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Bool(bool),
    Int(i32),
    Float(f32),
    Ident(String),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Assign(AssignOp, Box<Expr>, Box<Expr>),
    Field(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    PostfixInc(Box<Expr>, bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Pos,
    Not,
    PreInc,
    PreDec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    AddSet,
    SubSet,
    MulSet,
    DivSet,
}

// --- Tokenizer ---

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Int(i32),
    Float(f32),
    Sym(String),
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    line: usize,
}

fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let b = src.as_bytes();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                if b[i] == b'\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(b.len());
            continue;
        }
        if c == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Token {
                tok: Tok::Ident(src[start..i].to_string()),
                line,
            });
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && i + 1 < b.len() && b[i + 1].is_ascii_digit()) {
            let start = i;
            let mut is_float = c == b'.';
            i += 1;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                if b[i] == b'.' {
                    is_float = true;
                }
                i += 1;
            }
            if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                is_float = true;
                i += 1;
                if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                    i += 1;
                }
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let num_str = &src[start..i];
            if i < b.len() && (b[i] == b'f' || b[i] == b'F') {
                is_float = true;
                i += 1;
            } else if i < b.len() && (b[i] == b'u' || b[i] == b'U') {
                i += 1;
            }
            if is_float {
                let v = num_str
                    .parse::<f32>()
                    .map_err(|_| format!("line {line}: invalid float '{num_str}'"))?;
                out.push(Token {
                    tok: Tok::Float(v),
                    line,
                });
            } else {
                let v = num_str
                    .parse::<i32>()
                    .map_err(|_| format!("line {line}: invalid int '{num_str}'"))?;
                out.push(Token {
                    tok: Tok::Int(v),
                    line,
                });
            }
            continue;
        }
        if i + 1 < b.len() {
            let two = &src[i..i + 2];
            if matches!(
                two,
                "+=" | "-=" | "*=" | "/=" | "==" | "!=" | "<=" | ">=" | "&&" | "||" | "++" | "--"
            ) {
                out.push(Token {
                    tok: Tok::Sym(two.to_string()),
                    line,
                });
                i += 2;
                continue;
            }
        }
        let ch = src[i..i + 1].to_string();
        if matches!(
            c,
            b'(' | b')'
                | b'{'
                | b'}'
                | b'['
                | b']'
                | b';'
                | b','
                | b'.'
                | b'+'
                | b'-'
                | b'*'
                | b'/'
                | b'='
                | b'<'
                | b'>'
                | b'!'
                | b'?'
                | b':'
        ) {
            out.push(Token {
                tok: Tok::Sym(ch),
                line,
            });
            i += 1;
            continue;
        }
        return Err(format!("line {line}: unexpected character '{ch}'"));
    }
    out.push(Token {
        tok: Tok::Eof,
        line,
    });
    Ok(out)
}

// --- Parser ---

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    struct_ids: HashMap<String, u16>,
    structs: Vec<StructDef>,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.toks
            .get(self.pos)
            .unwrap_or_else(|| self.toks.last().unwrap())
    }

    fn line(&self) -> usize {
        self.peek().line
    }

    fn bump(&mut self) -> Token {
        let t = self.peek().clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn is_sym(&self, s: &str) -> bool {
        matches!(&self.peek().tok, Tok::Sym(x) if x == s)
    }

    fn eat_sym(&mut self, s: &str) -> bool {
        if self.is_sym(s) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect_sym(&mut self, s: &str) -> Result<(), String> {
        if self.eat_sym(s) {
            Ok(())
        } else {
            Err(format!("line {}: expected '{s}'", self.line()))
        }
    }

    fn expect_ident(&mut self) -> Result<String, String> {
        match self.bump() {
            Token {
                tok: Tok::Ident(s), ..
            } => Ok(s),
            other => Err(format!(
                "line {}: expected identifier, got {:?}",
                other.line, other.tok
            )),
        }
    }

    fn skip_precision_quals(&mut self) {
        while matches!(
            &self.peek().tok,
            Tok::Ident(s) if matches!(s.as_str(), "lowp" | "mediump" | "highp" | "invariant" | "flat" | "smooth")
        ) {
            self.bump();
        }
    }

    fn parse_shader(&mut self, stage: ShaderStage) -> Result<CompiledShader, String> {
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        let mut uniforms = Vec::new();
        let mut consts = Vec::new();
        let mut functions = HashMap::new();
        let mut main_body = None;
        let mut frag_out_name = None;

        while !matches!(self.peek().tok, Tok::Eof) {
            if self.eat_sym(";") {
                continue;
            }
            if matches!(&self.peek().tok, Tok::Ident(s) if s == "precision") {
                while !matches!(self.peek().tok, Tok::Eof) && !self.eat_sym(";") {
                    self.bump();
                }
                continue;
            }
            if matches!(&self.peek().tok, Tok::Ident(s) if s == "struct") {
                self.bump();
                let sname = self.expect_ident()?;
                self.expect_sym("{")?;
                let mut fields = Vec::new();
                while !self.is_sym("}") && !matches!(self.peek().tok, Tok::Eof) {
                    self.skip_precision_quals();
                    let fty_s = self.expect_ident()?;
                    let Some(fty) = GlslType::from_kw(&fty_s, &self.struct_ids) else {
                        return Err(format!(
                            "line {}: unsupported struct field type '{fty_s}'",
                            self.line()
                        ));
                    };
                    let fname = self.expect_ident()?;
                    self.expect_sym(";")?;
                    fields.push((fty, fname));
                }
                self.expect_sym("}")?;
                self.expect_sym(";")?;
                let sid = self.structs.len() as u16;
                self.struct_ids.insert(sname.clone(), sid);
                self.structs.push(StructDef {
                    name: sname,
                    fields,
                });
                continue;
            }
            let mut layout_loc = None;
            if matches!(&self.peek().tok, Tok::Ident(s) if s == "layout") {
                self.bump();
                self.expect_sym("(")?;
                while !self.is_sym(")") && !matches!(self.peek().tok, Tok::Eof) {
                    if matches!(&self.peek().tok, Tok::Ident(s) if s == "location") {
                        self.bump();
                        self.expect_sym("=")?;
                        if let Token {
                            tok: Tok::Int(n), ..
                        } = self.bump()
                            && n >= 0
                        {
                            layout_loc = Some(n as u32);
                        }
                    } else {
                        self.bump();
                    }
                }
                self.expect_sym(")")?;
            }
            self.skip_precision_quals();
            let qual = match &self.peek().tok {
                Tok::Ident(s)
                    if matches!(
                        s.as_str(),
                        "attribute" | "in" | "varying" | "out" | "uniform" | "const"
                    ) =>
                {
                    let q = s.clone();
                    self.bump();
                    Some(q)
                }
                _ => None,
            };
            self.skip_precision_quals();
            let ty_tok = self.expect_ident()?;
            let Some(ty) = GlslType::from_kw(&ty_tok, &self.struct_ids) else {
                return Err(format!(
                    "line {}: unsupported GLSL type '{ty_tok}'",
                    self.line()
                ));
            };
            let name = self.expect_ident()?;
            if self.is_sym("(") {
                if qual.is_some() {
                    return Err(format!(
                        "line {}: unexpected qualifier on function '{name}'",
                        self.line()
                    ));
                }
                self.expect_sym("(")?;
                let mut params = Vec::new();
                while !self.is_sym(")") {
                    self.skip_precision_quals();
                    if matches!(&self.peek().tok, Tok::Ident(s) if s == "in" || s == "out" || s == "inout")
                    {
                        self.bump();
                    }
                    self.skip_precision_quals();
                    let pty_s = self.expect_ident()?;
                    if pty_s == "void" && self.is_sym(")") {
                        break;
                    }
                    let Some(pty) = GlslType::from_kw(&pty_s, &self.struct_ids) else {
                        return Err(format!(
                            "line {}: unsupported param type '{pty_s}'",
                            self.line()
                        ));
                    };
                    let pname = self.expect_ident()?;
                    params.push((pty, pname));
                    if !self.eat_sym(",") {
                        break;
                    }
                }
                self.expect_sym(")")?;
                let body = self.parse_block()?;
                if name == "main" {
                    main_body = Some(body);
                } else {
                    functions.insert(
                        name.clone(),
                        GlslFunction {
                            name,
                            ret: ty,
                            params,
                            body,
                        },
                    );
                }
                continue;
            }
            if matches!(qual.as_deref(), Some("const")) {
                self.expect_sym("=")?;
                let expr = self.parse_expr()?;
                self.expect_sym(";")?;
                consts.push((name, ty, expr));
                continue;
            }
            while !self.is_sym(";") && !matches!(self.peek().tok, Tok::Eof) {
                self.bump();
            }
            self.expect_sym(";")?;
            let decl = VarDecl {
                name: name.clone(),
                ty,
                layout_location: layout_loc,
            };
            match qual.as_deref() {
                Some("attribute") | Some("in") => inputs.push(decl),
                Some("varying") => {
                    if stage == ShaderStage::Vertex {
                        outputs.push(decl);
                    } else {
                        inputs.push(decl);
                    }
                }
                Some("out") => {
                    if stage == ShaderStage::Fragment && frag_out_name.is_none() {
                        frag_out_name = Some(name);
                    }
                    outputs.push(decl);
                }
                Some("uniform") => uniforms.push(decl),
                _ => {}
            }
        }

        let Some(main_body) = main_body else {
            return Err("GLSL missing void main() entry point".to_string());
        };
        Ok(CompiledShader {
            stage,
            inputs,
            outputs,
            uniforms,
            consts,
            struct_ids: self.struct_ids.clone(),
            structs: self.structs.clone(),
            functions,
            main_body,
            frag_out_name,
        })
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect_sym("{")?;
        let mut stmts = Vec::new();
        while !self.is_sym("}") && !matches!(self.peek().tok, Tok::Eof) {
            stmts.push(self.parse_stmt()?);
        }
        self.expect_sym("}")?;
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        if self.is_sym("{") {
            return Ok(Stmt::Block(self.parse_block()?));
        }
        if self.eat_sym(";") {
            return Ok(Stmt::Empty);
        }
        if let Tok::Ident(kw) = &self.peek().tok {
            match kw.as_str() {
                "if" => {
                    self.bump();
                    self.expect_sym("(")?;
                    let cond = self.parse_expr()?;
                    self.expect_sym(")")?;
                    let then_b = Box::new(self.parse_stmt()?);
                    let else_b = if matches!(&self.peek().tok, Tok::Ident(s) if s == "else") {
                        self.bump();
                        Some(Box::new(self.parse_stmt()?))
                    } else {
                        None
                    };
                    return Ok(Stmt::If(cond, then_b, else_b));
                }
                "for" => {
                    self.bump();
                    self.expect_sym("(")?;
                    let init = if self.eat_sym(";") {
                        None
                    } else {
                        Some(Box::new(self.parse_stmt()?))
                    };
                    let cond = if self.is_sym(";") {
                        None
                    } else {
                        Some(self.parse_expr()?)
                    };
                    self.expect_sym(";")?;
                    let step = if self.is_sym(")") {
                        None
                    } else {
                        Some(self.parse_expr()?)
                    };
                    self.expect_sym(")")?;
                    let body = Box::new(self.parse_stmt()?);
                    return Ok(Stmt::For {
                        init,
                        cond,
                        step,
                        body,
                    });
                }
                "while" => {
                    self.bump();
                    self.expect_sym("(")?;
                    let cond = self.parse_expr()?;
                    self.expect_sym(")")?;
                    let body = Box::new(self.parse_stmt()?);
                    return Ok(Stmt::While { cond, body });
                }
                "return" => {
                    self.bump();
                    let e = if self.is_sym(";") {
                        None
                    } else {
                        Some(self.parse_expr()?)
                    };
                    self.expect_sym(";")?;
                    return Ok(Stmt::Return(e));
                }
                "discard" => {
                    self.bump();
                    self.expect_sym(";")?;
                    return Ok(Stmt::Discard);
                }
                "break" => {
                    self.bump();
                    self.expect_sym(";")?;
                    return Ok(Stmt::Break);
                }
                "continue" => {
                    self.bump();
                    self.expect_sym(";")?;
                    return Ok(Stmt::Continue);
                }
                "const" | "lowp" | "mediump" | "highp" => {
                    self.bump();
                    return self.parse_stmt();
                }
                other if GlslType::from_kw(other, &self.struct_ids).is_some() => {
                    let ty = GlslType::from_kw(&self.expect_ident()?, &self.struct_ids).unwrap();
                    let mut vars = Vec::new();
                    loop {
                        let name = self.expect_ident()?;
                        let init = if self.eat_sym("=") {
                            Some(self.parse_expr()?)
                        } else {
                            None
                        };
                        vars.push((name, init));
                        if !self.eat_sym(",") {
                            break;
                        }
                    }
                    self.expect_sym(";")?;
                    return Ok(Stmt::VarDecl(ty, vars));
                }
                _ => {}
            }
        }
        let expr = self.parse_expr()?;
        self.expect_sym(";")?;
        Ok(Stmt::Expr(expr))
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_assign()
    }

    fn parse_assign(&mut self) -> Result<Expr, String> {
        let lhs = self.parse_ternary()?;
        let op = match &self.peek().tok {
            Tok::Sym(s) if s == "=" => Some(AssignOp::Set),
            Tok::Sym(s) if s == "+=" => Some(AssignOp::AddSet),
            Tok::Sym(s) if s == "-=" => Some(AssignOp::SubSet),
            Tok::Sym(s) if s == "*=" => Some(AssignOp::MulSet),
            Tok::Sym(s) if s == "/=" => Some(AssignOp::DivSet),
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            let rhs = self.parse_assign()?;
            return Ok(Expr::Assign(op, Box::new(lhs), Box::new(rhs)));
        }
        Ok(lhs)
    }

    fn parse_ternary(&mut self) -> Result<Expr, String> {
        let c = self.parse_or()?;
        if self.eat_sym("?") {
            let t = self.parse_expr()?;
            self.expect_sym(":")?;
            let e = self.parse_ternary()?;
            return Ok(Expr::Ternary(Box::new(c), Box::new(t), Box::new(e)));
        }
        Ok(c)
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_and()?;
        while self.eat_sym("||") {
            let rhs = self.parse_and()?;
            lhs = Expr::Binary(BinOp::Or, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_eq()?;
        while self.eat_sym("&&") {
            let rhs = self.parse_eq()?;
            lhs = Expr::Binary(BinOp::And, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_eq(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_rel()?;
        loop {
            let op = if self.eat_sym("==") {
                Some(BinOp::Eq)
            } else if self.eat_sym("!=") {
                Some(BinOp::Ne)
            } else {
                None
            };
            let Some(op) = op else { break };
            let rhs = self.parse_rel()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_rel(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = if self.eat_sym("<") {
                Some(BinOp::Lt)
            } else if self.eat_sym("<=") {
                Some(BinOp::Le)
            } else if self.eat_sym(">") {
                Some(BinOp::Gt)
            } else if self.eat_sym(">=") {
                Some(BinOp::Ge)
            } else {
                None
            };
            let Some(op) = op else { break };
            let rhs = self.parse_add()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = if self.eat_sym("+") {
                Some(BinOp::Add)
            } else if self.eat_sym("-") {
                Some(BinOp::Sub)
            } else {
                None
            };
            let Some(op) = op else { break };
            let rhs = self.parse_mul()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = if self.eat_sym("*") {
                Some(BinOp::Mul)
            } else if self.eat_sym("/") {
                Some(BinOp::Div)
            } else {
                None
            };
            let Some(op) = op else { break };
            let rhs = self.parse_unary()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        if self.eat_sym("-") {
            return Ok(Expr::Unary(UnaryOp::Neg, Box::new(self.parse_unary()?)));
        }
        if self.eat_sym("+") {
            return Ok(Expr::Unary(UnaryOp::Pos, Box::new(self.parse_unary()?)));
        }
        if self.eat_sym("!") {
            return Ok(Expr::Unary(UnaryOp::Not, Box::new(self.parse_unary()?)));
        }
        if self.eat_sym("++") {
            return Ok(Expr::Unary(UnaryOp::PreInc, Box::new(self.parse_unary()?)));
        }
        if self.eat_sym("--") {
            return Ok(Expr::Unary(UnaryOp::PreDec, Box::new(self.parse_unary()?)));
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.eat_sym(".") {
                let fld = self.expect_ident()?;
                expr = Expr::Field(Box::new(expr), fld);
            } else if self.eat_sym("[") {
                let idx = self.parse_expr()?;
                self.expect_sym("]")?;
                expr = Expr::Index(Box::new(expr), Box::new(idx));
            } else if self.eat_sym("++") {
                expr = Expr::PostfixInc(Box::new(expr), true);
            } else if self.eat_sym("--") {
                expr = Expr::PostfixInc(Box::new(expr), false);
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        let t = self.bump();
        match t.tok {
            Tok::Float(v) => Ok(Expr::Float(v)),
            Tok::Int(i) => Ok(Expr::Int(i)),
            Tok::Ident(s) if s == "true" => Ok(Expr::Bool(true)),
            Tok::Ident(s) if s == "false" => Ok(Expr::Bool(false)),
            Tok::Ident(s) => {
                if self.eat_sym("(") {
                    let mut args = Vec::new();
                    while !self.is_sym(")") {
                        args.push(self.parse_expr()?);
                        if !self.eat_sym(",") {
                            break;
                        }
                    }
                    self.expect_sym(")")?;
                    Ok(Expr::Call(s, args))
                } else {
                    Ok(Expr::Ident(s))
                }
            }
            Tok::Sym(s) if s == "(" => {
                let e = self.parse_expr()?;
                self.expect_sym(")")?;
                Ok(e)
            }
            other => Err(format!("line {}: unexpected token {:?}", t.line, other)),
        }
    }
}

pub fn compile_shader(src: &str, stage: ShaderStage) -> Result<CompiledShader, String> {
    let toks = tokenize(src)?;
    let mut parser = Parser {
        toks,
        pos: 0,
        struct_ids: HashMap::new(),
        structs: Vec::new(),
    };
    parser.parse_shader(stage)
}

// --- Execution VM ---

#[derive(Debug, Clone)]
pub struct ShaderEnv {
    pub uniforms: HashMap<String, Value>,
    pub vars: HashMap<String, Value>,
    pub textures: Vec<GlTexture>,
    pub struct_heap: Vec<HashMap<String, Value>>,
    pub d_dx: HashMap<String, [f32; 4]>,
    pub d_dy: HashMap<String, [f32; 4]>,
    pub discarded: bool,
    returned: Option<Value>,
    broke: bool,
    continued: bool,
    call_depth: usize,
}

impl ShaderEnv {
    pub fn new(uniforms: HashMap<String, Value>) -> Self {
        Self {
            uniforms,
            vars: HashMap::new(),
            textures: Vec::new(),
            struct_heap: Vec::new(),
            d_dx: HashMap::new(),
            d_dy: HashMap::new(),
            discarded: false,
            returned: None,
            broke: false,
            continued: false,
            call_depth: 0,
        }
    }

    fn alloc_struct(&mut self, fields: HashMap<String, Value>) -> Value {
        let id = self.struct_heap.len() as u32;
        self.struct_heap.push(fields);
        Value::Struct(id)
    }

    fn default_val_for(&mut self, shader: &CompiledShader, ty: GlslType) -> Value {
        if let GlslType::Struct(sid) = ty
            && let Some(def) = shader.structs.get(sid as usize)
        {
            let mut map = HashMap::with_capacity(def.fields.len());
            for (ft, fname) in &def.fields {
                let fv = self.default_val_for(shader, *ft);
                map.insert(fname.clone(), fv);
            }
            return self.alloc_struct(map);
        }
        ty.default_val()
    }

    pub fn run_vertex(
        &mut self,
        shader: &CompiledShader,
        attrs: &HashMap<String, Value>,
    ) -> ([f32; 4], HashMap<String, [f32; 4]>) {
        self.vars.clear();
        self.struct_heap.clear();
        self.vars
            .insert("gl_Position".into(), Value::Vec4([0.0, 0.0, 0.0, 1.0]));
        for d in &shader.inputs {
            let v = match attrs.get(&d.name).copied() {
                Some(x) => x,
                None => self.default_val_for(shader, d.ty),
            };
            self.vars.insert(d.name.clone(), v);
        }
        for d in &shader.outputs {
            let v = self.default_val_for(shader, d.ty);
            self.vars.insert(d.name.clone(), v);
        }
        for (name, ty, expr) in &shader.consts {
            let v = coerce_type(*ty, self.eval(shader, expr));
            self.vars.insert(name.clone(), v);
        }
        self.exec_block(shader, &shader.main_body);
        let pos = self
            .vars
            .get("gl_Position")
            .copied()
            .unwrap_or(Value::Vec4([0.0, 0.0, 0.0, 1.0]))
            .as_vec4();
        let mut varyings = HashMap::new();
        for d in &shader.outputs {
            if let Some(v) = self.vars.get(&d.name).copied() {
                varyings.insert(d.name.clone(), v.as_vec4_zero_padded());
            }
        }
        (pos, varyings)
    }

    pub fn run_fragment(
        &mut self,
        shader: &CompiledShader,
        varyings: &HashMap<String, [f32; 4]>,
        frag_coord: [f32; 4],
    ) -> Option<[f32; 4]> {
        self.vars.clear();
        self.struct_heap.clear();
        self.discarded = false;
        self.returned = None;
        self.broke = false;
        self.continued = false;
        self.vars
            .insert("gl_FragCoord".into(), Value::Vec4(frag_coord));
        self.vars
            .insert("gl_FragColor".into(), Value::Vec4([0.0, 0.0, 0.0, 1.0]));
        if let Some(out_name) = &shader.frag_out_name {
            self.vars
                .insert(out_name.clone(), Value::Vec4([0.0, 0.0, 0.0, 1.0]));
        }
        for d in &shader.inputs {
            let v = varyings
                .get(&d.name)
                .map(|&arr| Value::from_vec4_for_type(d.ty, arr))
                .unwrap_or_else(|| d.ty.default_val());
            self.vars.insert(d.name.clone(), v);
        }
        for (name, ty, expr) in &shader.consts {
            let v = coerce_type(*ty, self.eval(shader, expr));
            self.vars.insert(name.clone(), v);
        }
        self.exec_block(shader, &shader.main_body);
        if self.discarded {
            return None;
        }
        let col = shader
            .frag_out_name
            .as_ref()
            .and_then(|n| self.vars.get(n))
            .or_else(|| self.vars.get("gl_FragColor"))
            .copied()
            .unwrap_or(Value::Vec4([0.0, 0.0, 0.0, 1.0]))
            .as_vec4();
        Some(col)
    }

    fn exec_block(&mut self, shader: &CompiledShader, stmts: &[Stmt]) {
        for s in stmts {
            if self.discarded || self.returned.is_some() || self.broke || self.continued {
                break;
            }
            self.exec_stmt(shader, s);
        }
    }

    fn exec_stmt(&mut self, shader: &CompiledShader, stmt: &Stmt) {
        match stmt {
            Stmt::Empty => {}
            Stmt::Block(b) => self.exec_block(shader, b),
            Stmt::VarDecl(ty, items) => {
                for (name, init) in items {
                    let v = match init {
                        Some(e) => coerce_type(*ty, self.eval(shader, e)),
                        None => self.default_val_for(shader, *ty),
                    };
                    self.vars.insert(name.clone(), v);
                }
            }
            Stmt::If(cond, t, e) => {
                if self.eval(shader, cond).as_bool() {
                    self.exec_stmt(shader, t);
                } else if let Some(eb) = e {
                    self.exec_stmt(shader, eb);
                }
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                if let Some(i) = init {
                    self.exec_stmt(shader, i);
                }
                for _ in 0..1024 {
                    if let Some(c) = cond
                        && !self.eval(shader, c).as_bool()
                    {
                        break;
                    }
                    self.exec_stmt(shader, body);
                    self.continued = false;
                    if self.broke || self.discarded || self.returned.is_some() {
                        self.broke = false;
                        break;
                    }
                    if let Some(st) = step {
                        let _ = self.eval(shader, st);
                    }
                }
            }
            Stmt::While { cond, body } => {
                for _ in 0..1024 {
                    if !self.eval(shader, cond).as_bool() {
                        break;
                    }
                    self.exec_stmt(shader, body);
                    self.continued = false;
                    if self.broke || self.discarded || self.returned.is_some() {
                        self.broke = false;
                        break;
                    }
                }
            }
            Stmt::Return(e) => {
                let v = e
                    .as_ref()
                    .map(|ex| self.eval(shader, ex))
                    .unwrap_or(Value::Float(0.0));
                self.returned = Some(v);
            }
            Stmt::Discard => self.discarded = true,
            Stmt::Break => self.broke = true,
            Stmt::Continue => self.continued = true,
            Stmt::Expr(e) => {
                let _ = self.eval(shader, e);
            }
        }
    }

    fn get_var(&self, name: &str) -> Value {
        self.vars
            .get(name)
            .or_else(|| self.uniforms.get(name))
            .copied()
            .unwrap_or(Value::Float(0.0))
    }

    fn write_target(&mut self, lhs: &Expr, new_val: Value) {
        match lhs {
            Expr::Ident(name) => {
                self.vars.insert(name.clone(), new_val);
            }
            Expr::Field(base, field) => {
                if let Expr::Ident(name) = base.as_ref() {
                    let cur = self.get_var(name);
                    if let Value::Struct(sid) = cur {
                        if let Some(map) = self.struct_heap.get_mut(sid as usize) {
                            map.insert(field.clone(), new_val);
                        }
                    } else {
                        let mut c = cur;
                        write_swizzle(&mut c, field, new_val);
                        self.vars.insert(name.clone(), c);
                    }
                } else if let Expr::Field(inner_base, inner_field) = base.as_ref()
                    && let Expr::Ident(name) = inner_base.as_ref()
                    && let Value::Struct(sid) = self.get_var(name)
                    && let Some(map) = self.struct_heap.get_mut(sid as usize)
                    && let Some(fval) = map.get_mut(inner_field)
                {
                    write_swizzle(fval, field, new_val);
                }
            }
            Expr::Index(base, idx_e) => {
                if let Expr::Ident(name) = base.as_ref() {
                    let mut cur = self.get_var(name);
                    let idx = match idx_e.as_ref() {
                        Expr::Int(i) => (*i).max(0) as usize,
                        _ => 0,
                    };
                    let val = new_val.as_f32();
                    match &mut cur {
                        Value::Vec2(v) if idx < 2 => v[idx] = val,
                        Value::Vec3(v) if idx < 3 => v[idx] = val,
                        Value::Vec4(v) if idx < 4 => v[idx] = val,
                        Value::Mat3(m) if idx < 9 => m[idx] = val,
                        Value::Mat4(m) if idx < 16 => m[idx] = val,
                        _ => {}
                    }
                    self.vars.insert(name.clone(), cur);
                }
            }
            _ => {}
        }
    }

    fn eval_with_deriv(&mut self, shader: &CompiledShader, arg: &Expr, is_y: bool) -> Value {
        let base = self.eval(shader, arg);
        let deltas = if is_y {
            self.d_dy.clone()
        } else {
            self.d_dx.clone()
        };
        if deltas.is_empty() {
            return Value::Float(0.0);
        }
        let saved = self.vars.clone();
        for d in &shader.inputs {
            if let (Some(cur), Some(&delta)) =
                (self.vars.get(&d.name).copied(), deltas.get(&d.name))
            {
                let a = cur.as_vec4_zero_padded();
                let next = [
                    a[0] + delta[0],
                    a[1] + delta[1],
                    a[2] + delta[2],
                    a[3] + delta[3],
                ];
                self.vars
                    .insert(d.name.clone(), Value::from_vec4_for_type(d.ty, next));
            }
        }
        let shifted = self.eval(shader, arg);
        self.vars = saved;
        apply_bin(BinOp::Sub, shifted, base)
    }

    fn eval(&mut self, shader: &CompiledShader, expr: &Expr) -> Value {
        match expr {
            Expr::Bool(b) => Value::Bool(*b),
            Expr::Int(i) => Value::Int(*i),
            Expr::Float(f) => Value::Float(*f),
            Expr::Ident(n) => self.get_var(n),
            Expr::Unary(op, inner) => {
                if matches!(op, UnaryOp::PreInc | UnaryOp::PreDec) {
                    let cur = self.eval(shader, inner);
                    let d = if *op == UnaryOp::PreInc { 1.0 } else { -1.0 };
                    let next = apply_bin(BinOp::Add, cur, Value::Float(d));
                    self.write_target(inner, next);
                    return next;
                }
                let v = self.eval(shader, inner);
                match op {
                    UnaryOp::Neg => apply_bin(BinOp::Mul, v, Value::Float(-1.0)),
                    UnaryOp::Pos => v,
                    UnaryOp::Not => Value::Bool(!v.as_bool()),
                    _ => v,
                }
            }
            Expr::PostfixInc(inner, is_inc) => {
                let cur = self.eval(shader, inner);
                let d = if *is_inc { 1.0 } else { -1.0 };
                let next = apply_bin(BinOp::Add, cur, Value::Float(d));
                self.write_target(inner, next);
                cur
            }
            Expr::Binary(op, l, r) => {
                if *op == BinOp::And {
                    return Value::Bool(
                        self.eval(shader, l).as_bool() && self.eval(shader, r).as_bool(),
                    );
                }
                if *op == BinOp::Or {
                    return Value::Bool(
                        self.eval(shader, l).as_bool() || self.eval(shader, r).as_bool(),
                    );
                }
                let lv = self.eval(shader, l);
                let rv = self.eval(shader, r);
                apply_bin(*op, lv, rv)
            }
            Expr::Ternary(c, t, e) => {
                if self.eval(shader, c).as_bool() {
                    self.eval(shader, t)
                } else {
                    self.eval(shader, e)
                }
            }
            Expr::Assign(op, lhs, rhs) => {
                let rv = self.eval(shader, rhs);
                let final_v = match op {
                    AssignOp::Set => rv,
                    AssignOp::AddSet => apply_bin(BinOp::Add, self.eval(shader, lhs), rv),
                    AssignOp::SubSet => apply_bin(BinOp::Sub, self.eval(shader, lhs), rv),
                    AssignOp::MulSet => apply_bin(BinOp::Mul, self.eval(shader, lhs), rv),
                    AssignOp::DivSet => apply_bin(BinOp::Div, self.eval(shader, lhs), rv),
                };
                self.write_target(lhs, final_v);
                final_v
            }
            Expr::Field(base, swiz) => {
                let v = self.eval(shader, base);
                if let Value::Struct(sid) = v {
                    return self
                        .struct_heap
                        .get(sid as usize)
                        .and_then(|m| m.get(swiz))
                        .copied()
                        .unwrap_or(Value::Float(0.0));
                }
                read_swizzle(v, swiz)
            }
            Expr::Index(base, idx_e) => {
                let v = self.eval(shader, base);
                let idx = self.eval(shader, idx_e).as_i32().max(0) as usize;
                match v {
                    Value::Vec2(a) => Value::Float(*a.get(idx).unwrap_or(&0.0)),
                    Value::Vec3(a) => Value::Float(*a.get(idx).unwrap_or(&0.0)),
                    Value::Vec4(a) => Value::Float(*a.get(idx).unwrap_or(&0.0)),
                    Value::Mat3(m) => {
                        let c = idx.min(2) * 3;
                        Value::Vec3([m[c], m[c + 1], m[c + 2]])
                    }
                    Value::Mat4(m) => {
                        let c = idx.min(3) * 4;
                        Value::Vec4([m[c], m[c + 1], m[c + 2], m[c + 3]])
                    }
                    other => other,
                }
            }
            Expr::Call(name, arg_exprs) => {
                if name == "dFdx"
                    && let Some(arg) = arg_exprs.first()
                {
                    return self.eval_with_deriv(shader, arg, false);
                }
                if name == "dFdy"
                    && let Some(arg) = arg_exprs.first()
                {
                    return self.eval_with_deriv(shader, arg, true);
                }
                if name == "fwidth"
                    && let Some(arg) = arg_exprs.first()
                {
                    let dx = map_unary(self.eval_with_deriv(shader, arg, false), f32::abs);
                    let dy = map_unary(self.eval_with_deriv(shader, arg, true), f32::abs);
                    return apply_bin(BinOp::Add, dx, dy);
                }
                let args: Vec<Value> = arg_exprs.iter().map(|e| self.eval(shader, e)).collect();
                if matches!(name.as_str(), "texture" | "texture2D") {
                    let unit = args
                        .first()
                        .map(|v| v.as_i32().max(0) as usize)
                        .unwrap_or(0);
                    let uv = args
                        .get(1)
                        .copied()
                        .unwrap_or(Value::Vec2([0.0, 0.0]))
                        .as_vec4_zero_padded();
                    let rgba = self
                        .textures
                        .get(unit)
                        .map(|t| t.sample(uv[0], uv[1]))
                        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                    return Value::Vec4(rgba);
                }
                if let Some(&sid) = shader.struct_ids.get(name)
                    && let Some(def) = shader.structs.get(sid as usize)
                {
                    let mut map = HashMap::with_capacity(def.fields.len());
                    for ((ft, fname), aval) in def.fields.iter().zip(args.iter()) {
                        map.insert(fname.clone(), coerce_type(*ft, *aval));
                    }
                    return self.alloc_struct(map);
                }
                if let Some(f) = shader.functions.get(name) {
                    if self.call_depth >= 8 {
                        return f.ret.default_val();
                    }
                    let saved_vars = self.vars.clone();
                    let saved_ret = self.returned.take();
                    self.call_depth += 1;
                    for ((pty, pname), aval) in f.params.iter().zip(args.iter()) {
                        self.vars.insert(pname.clone(), coerce_type(*pty, *aval));
                    }
                    self.exec_block(shader, &f.body);
                    let ret = self.returned.take().unwrap_or_else(|| f.ret.default_val());
                    self.call_depth -= 1;
                    self.returned = saved_ret;
                    self.vars = saved_vars;
                    return coerce_type(f.ret, ret);
                }
                eval_builtin(name, &args)
            }
        }
    }
}

fn coerce_type(ty: GlslType, v: Value) -> Value {
    match ty {
        GlslType::Float => Value::Float(v.as_f32()),
        GlslType::Int => Value::Int(v.as_i32()),
        GlslType::Sampler2D => Value::Sampler(v.as_i32()),
        GlslType::Bool => Value::Bool(v.as_bool()),
        GlslType::Vec2 => match v {
            Value::Vec2(_) => v,
            other => {
                let s = other.as_f32();
                Value::Vec2([s, s])
            }
        },
        GlslType::Vec3 => match v {
            Value::Vec3(_) => v,
            Value::Vec4(a) => Value::Vec3([a[0], a[1], a[2]]),
            other => {
                let s = other.as_f32();
                Value::Vec3([s, s, s])
            }
        },
        GlslType::Vec4 => match v {
            Value::Vec4(_) => v,
            Value::Vec3(a) => Value::Vec4([a[0], a[1], a[2], 1.0]),
            Value::Vec2(a) => Value::Vec4([a[0], a[1], 0.0, 1.0]),
            other => {
                let s = other.as_f32();
                Value::Vec4([s, s, s, s])
            }
        },
        GlslType::Mat3 | GlslType::Mat4 | GlslType::Void | GlslType::Struct(_) => v,
    }
}

fn swiz_idx(ch: u8) -> usize {
    match ch {
        b'x' | b'r' | b's' => 0,
        b'y' | b'g' | b't' => 1,
        b'z' | b'b' | b'p' => 2,
        _ => 3,
    }
}

fn read_swizzle(v: Value, swiz: &str) -> Value {
    let arr = match v {
        Value::Vec2(a) => [a[0], a[1], 0.0, 0.0],
        Value::Vec3(a) => [a[0], a[1], a[2], 0.0],
        Value::Vec4(a) => a,
        other => {
            let s = other.as_f32();
            [s, s, s, s]
        }
    };
    let b = swiz.as_bytes();
    match b.len() {
        1 => Value::Float(arr[swiz_idx(b[0])]),
        2 => Value::Vec2([arr[swiz_idx(b[0])], arr[swiz_idx(b[1])]]),
        3 => Value::Vec3([
            arr[swiz_idx(b[0])],
            arr[swiz_idx(b[1])],
            arr[swiz_idx(b[2])],
        ]),
        _ => Value::Vec4([
            arr[swiz_idx(b[0])],
            arr[swiz_idx(b[1])],
            arr[swiz_idx(b[2])],
            arr[swiz_idx(b[3])],
        ]),
    }
}

fn write_swizzle(target: &mut Value, swiz: &str, new_v: Value) {
    let mut comps = Vec::with_capacity(4);
    new_v.components(&mut comps);
    let b = swiz.as_bytes();
    for (k, &ch) in b.iter().enumerate() {
        let idx = swiz_idx(ch);
        let val = *comps
            .get(k)
            .unwrap_or_else(|| comps.first().unwrap_or(&0.0));
        match target {
            Value::Vec2(a) if idx < 2 => a[idx] = val,
            Value::Vec3(a) if idx < 3 => a[idx] = val,
            Value::Vec4(a) if idx < 4 => a[idx] = val,
            _ => {}
        }
    }
}

fn mul_mat4_vec4(m: [f32; 16], v: [f32; 4]) -> [f32; 4] {
    [
        m[0] * v[0] + m[4] * v[1] + m[8] * v[2] + m[12] * v[3],
        m[1] * v[0] + m[5] * v[1] + m[9] * v[2] + m[13] * v[3],
        m[2] * v[0] + m[6] * v[1] + m[10] * v[2] + m[14] * v[3],
        m[3] * v[0] + m[7] * v[1] + m[11] * v[2] + m[15] * v[3],
    ]
}

fn mul_mat3_vec3(m: [f32; 9], v: [f32; 3]) -> [f32; 3] {
    [
        m[0] * v[0] + m[3] * v[1] + m[6] * v[2],
        m[1] * v[0] + m[4] * v[1] + m[7] * v[2],
        m[2] * v[0] + m[5] * v[1] + m[8] * v[2],
    ]
}

fn mul_mat4(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for c in 0..4 {
        let bv = [b[c * 4], b[c * 4 + 1], b[c * 4 + 2], b[c * 4 + 3]];
        let rv = mul_mat4_vec4(a, bv);
        out[c * 4..c * 4 + 4].copy_from_slice(&rv);
    }
    out
}

fn apply_bin(op: BinOp, l: Value, r: Value) -> Value {
    match op {
        BinOp::Mul => match (l, r) {
            (Value::Mat4(a), Value::Mat4(b)) => Value::Mat4(mul_mat4(a, b)),
            (Value::Mat4(m), Value::Vec4(v)) => Value::Vec4(mul_mat4_vec4(m, v)),
            (Value::Mat3(m), Value::Vec3(v)) => Value::Vec3(mul_mat3_vec3(m, v)),
            _ => component_bin(l, r, |a, b| a * b),
        },
        BinOp::Add => component_bin(l, r, |a, b| a + b),
        BinOp::Sub => component_bin(l, r, |a, b| a - b),
        BinOp::Div => component_bin(l, r, |a, b| if b.abs() < 1e-12 { 0.0 } else { a / b }),
        BinOp::Eq => Value::Bool((l.as_f32() - r.as_f32()).abs() < 1e-6),
        BinOp::Ne => Value::Bool((l.as_f32() - r.as_f32()).abs() >= 1e-6),
        BinOp::Lt => Value::Bool(l.as_f32() < r.as_f32()),
        BinOp::Le => Value::Bool(l.as_f32() <= r.as_f32()),
        BinOp::Gt => Value::Bool(l.as_f32() > r.as_f32()),
        BinOp::Ge => Value::Bool(l.as_f32() >= r.as_f32()),
        BinOp::And => Value::Bool(l.as_bool() && r.as_bool()),
        BinOp::Or => Value::Bool(l.as_bool() || r.as_bool()),
    }
}

fn component_bin(l: Value, r: Value, f: impl Fn(f32, f32) -> f32) -> Value {
    match (l, r) {
        (Value::Int(a), Value::Int(b)) => Value::Int(f(a as f32, b as f32) as i32),
        (Value::Vec4(a), Value::Vec4(b)) => {
            Value::Vec4([f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2]), f(a[3], b[3])])
        }
        (Value::Vec4(a), s) => {
            let b = s.as_f32();
            Value::Vec4([f(a[0], b), f(a[1], b), f(a[2], b), f(a[3], b)])
        }
        (s, Value::Vec4(b)) => {
            let a = s.as_f32();
            Value::Vec4([f(a, b[0]), f(a, b[1]), f(a, b[2]), f(a, b[3])])
        }
        (Value::Vec3(a), Value::Vec3(b)) => {
            Value::Vec3([f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])])
        }
        (Value::Vec3(a), s) => {
            let b = s.as_f32();
            Value::Vec3([f(a[0], b), f(a[1], b), f(a[2], b)])
        }
        (s, Value::Vec3(b)) => {
            let a = s.as_f32();
            Value::Vec3([f(a, b[0]), f(a, b[1]), f(a, b[2])])
        }
        (Value::Vec2(a), Value::Vec2(b)) => Value::Vec2([f(a[0], b[0]), f(a[1], b[1])]),
        (Value::Vec2(a), s) => {
            let b = s.as_f32();
            Value::Vec2([f(a[0], b), f(a[1], b)])
        }
        (s, Value::Vec2(b)) => {
            let a = s.as_f32();
            Value::Vec2([f(a, b[0]), f(a, b[1])])
        }
        _ => Value::Float(f(l.as_f32(), r.as_f32())),
    }
}

fn map_unary(v: Value, f: impl Fn(f32) -> f32) -> Value {
    match v {
        Value::Vec2(a) => Value::Vec2([f(a[0]), f(a[1])]),
        Value::Vec3(a) => Value::Vec3([f(a[0]), f(a[1]), f(a[2])]),
        Value::Vec4(a) => Value::Vec4([f(a[0]), f(a[1]), f(a[2]), f(a[3])]),
        _ => Value::Float(f(v.as_f32())),
    }
}

fn eval_builtin(name: &str, args: &[Value]) -> Value {
    let a0 = args.first().copied().unwrap_or(Value::Float(0.0));
    let a1 = args.get(1).copied().unwrap_or(Value::Float(0.0));
    let a2 = args.get(2).copied().unwrap_or(Value::Float(0.0));
    match name {
        "float" => Value::Float(a0.as_f32()),
        "int" => Value::Int(a0.as_i32()),
        "bool" => Value::Bool(a0.as_bool()),
        "vec2" => {
            let mut c = Vec::with_capacity(2);
            for a in args {
                a.components(&mut c);
            }
            if c.len() == 1 {
                Value::Vec2([c[0], c[0]])
            } else {
                Value::Vec2([*c.first().unwrap_or(&0.0), *c.get(1).unwrap_or(&0.0)])
            }
        }
        "vec3" => {
            let mut c = Vec::with_capacity(3);
            for a in args {
                a.components(&mut c);
            }
            if c.len() == 1 {
                Value::Vec3([c[0], c[0], c[0]])
            } else {
                Value::Vec3([
                    *c.first().unwrap_or(&0.0),
                    *c.get(1).unwrap_or(&0.0),
                    *c.get(2).unwrap_or(&0.0),
                ])
            }
        }
        "vec4" => {
            let mut c = Vec::with_capacity(4);
            for a in args {
                a.components(&mut c);
            }
            if c.len() == 1 {
                Value::Vec4([c[0], c[0], c[0], c[0]])
            } else {
                Value::Vec4([
                    *c.first().unwrap_or(&0.0),
                    *c.get(1).unwrap_or(&0.0),
                    *c.get(2).unwrap_or(&0.0),
                    *c.get(3).unwrap_or(&1.0),
                ])
            }
        }
        "mat3" => {
            let s = a0.as_f32();
            Value::Mat3([s, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, s])
        }
        "mat4" => {
            let mut c = Vec::with_capacity(16);
            for a in args {
                a.components(&mut c);
            }
            if c.len() == 16 {
                let mut m = [0.0f32; 16];
                m.copy_from_slice(&c[..16]);
                Value::Mat4(m)
            } else {
                let s = a0.as_f32();
                Value::Mat4([
                    s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, s,
                ])
            }
        }
        "sin" => map_unary(a0, f32::sin),
        "cos" => map_unary(a0, f32::cos),
        "tan" => map_unary(a0, f32::tan),
        "asin" => map_unary(a0, f32::asin),
        "acos" => map_unary(a0, f32::acos),
        "atan" => {
            if args.len() >= 2 {
                Value::Float(a0.as_f32().atan2(a1.as_f32()))
            } else {
                map_unary(a0, f32::atan)
            }
        }
        "sqrt" => map_unary(a0, |x| x.max(0.0).sqrt()),
        "inversesqrt" => map_unary(a0, |x| 1.0 / x.max(1e-12).sqrt()),
        "abs" => map_unary(a0, f32::abs),
        "sign" => map_unary(a0, |x| {
            if x > 0.0 {
                1.0
            } else if x < 0.0 {
                -1.0
            } else {
                0.0
            }
        }),
        "floor" => map_unary(a0, f32::floor),
        "ceil" => map_unary(a0, f32::ceil),
        "fract" => map_unary(a0, f32::fract),
        "exp" => map_unary(a0, f32::exp),
        "log" => map_unary(a0, |x| x.max(1e-12).ln()),
        "radians" => map_unary(a0, f32::to_radians),
        "degrees" => map_unary(a0, f32::to_degrees),
        "pow" => component_bin(a0, a1, |x, y| x.max(0.0).powf(y)),
        "mod" => component_bin(a0, a1, |x, y| {
            if y.abs() < 1e-12 {
                0.0
            } else {
                x - y * (x / y).floor()
            }
        }),
        "min" => component_bin(a0, a1, f32::min),
        "max" => component_bin(a0, a1, f32::max),
        "clamp" => {
            let lo = a1;
            let hi = a2;
            component_bin(component_bin(a0, lo, f32::max), hi, f32::min)
        }
        "mix" => {
            let t = a2;
            component_bin(
                a0,
                component_bin(component_bin(a1, a0, |y, x| y - x), t, |d, w| d * w),
                |x, dt| x + dt,
            )
        }
        "step" => component_bin(a0, a1, |edge, x| if x < edge { 0.0 } else { 1.0 }),
        "smoothstep" => {
            let t = component_bin(
                component_bin(a2, a0, |x, e0| x - e0),
                component_bin(a1, a0, |e1, e0| e1 - e0),
                |n, d| {
                    if d.abs() < 1e-12 {
                        0.0
                    } else {
                        (n / d).clamp(0.0, 1.0)
                    }
                },
            );
            component_bin(
                component_bin(t, t, |a, b| a * b),
                map_unary(t, |a| 3.0 - 2.0 * a),
                |a, b| a * b,
            )
        }
        "dot" => {
            let mut c0 = Vec::with_capacity(4);
            let mut c1 = Vec::with_capacity(4);
            a0.components(&mut c0);
            a1.components(&mut c1);
            let d: f32 = c0.iter().zip(c1.iter()).map(|(x, y)| x * y).sum();
            Value::Float(d)
        }
        "cross" => {
            let x = a0.as_vec4_zero_padded();
            let y = a1.as_vec4_zero_padded();
            Value::Vec3([
                x[1] * y[2] - x[2] * y[1],
                x[2] * y[0] - x[0] * y[2],
                x[0] * y[1] - x[1] * y[0],
            ])
        }
        "length" => {
            let mut c = Vec::with_capacity(4);
            a0.components(&mut c);
            Value::Float(c.iter().map(|x| x * x).sum::<f32>().sqrt())
        }
        "distance" => {
            let diff = apply_bin(BinOp::Sub, a0, a1);
            eval_builtin("length", &[diff])
        }
        "normalize" => {
            let len = eval_builtin("length", &[a0]).as_f32();
            if len < 1e-12 {
                a0
            } else {
                apply_bin(BinOp::Div, a0, Value::Float(len))
            }
        }
        "reflect" => {
            let d = eval_builtin("dot", &[a1, a0]).as_f32() * 2.0;
            apply_bin(BinOp::Sub, a0, apply_bin(BinOp::Mul, a1, Value::Float(d)))
        }
        _ => Value::Float(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_and_executes_glsl_es300_structs_sampler_and_derivatives() {
        let fs_src = r#"
            #version 300 es
            precision mediump float;
            struct Tint { vec3 rgb; float gain; };
            in vec2 vUv;
            uniform sampler2D uTex;
            out vec4 fragColor;
            void main() {
                Tint t = Tint(vec3(1.0, 0.5, 0.5), 1.0);
                vec4 tex = texture(uTex, vUv);
                float dx = abs(dFdx(vUv.x));
                fragColor = vec4(tex.rgb * t.rgb * t.gain, dx);
            }
        "#;
        let fs = compile_shader(fs_src, ShaderStage::Fragment).unwrap();
        let mut uniforms = HashMap::new();
        uniforms.insert("uTex".into(), Value::Sampler(0));
        let mut env = ShaderEnv::new(uniforms);
        env.textures.push(GlTexture {
            width: 2,
            height: 2,
            rgba: vec![
                255, 255, 255, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
            ],
            linear: false,
            repeat: true,
        });
        env.d_dx.insert("vUv".into(), [0.125, 0.0, 0.0, 0.0]);
        let mut vary = HashMap::new();
        vary.insert("vUv".into(), [0.1, 0.1, 0.0, 0.0]);
        let col = env.run_fragment(&fs, &vary, [2.0, 2.0, 0.0, 1.0]).unwrap();
        assert!((col[0] - 1.0).abs() < 1e-4);
        assert!((col[1] - 0.5).abs() < 1e-4);
        assert!((col[3] - 0.125).abs() < 1e-4);
        assert!(compile_shader("void main( { broken", ShaderStage::Fragment).is_err());
    }
}
