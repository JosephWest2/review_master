//! Parsing, highlighting and navigation within a snapshot.
pub mod fallback;
mod highlight;
mod rust_attributes;
pub use highlight::{Styles, Token};
use serde::Serialize;
use std::{ops::ControlFlow, sync::OnceLock, time::Instant};
pub use tree_sitter;
use tree_sitter::{Language, ParseOptions, Parser, Query, Tree};

/// Process-local caches never survive a change to the linked grammars or queries.
pub const QUERY_VERSION: u32 = 3;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Grammar {
    Rust,
    Typescript,
    Tsx,
    Javascript,
    Jsx,
    Python,
    Go,
    C,
    Cpp,
    Java,
    CSharp,
    Php,
    Markdown,
    Json,
    Toml,
    Yaml,
    Html,
    Css,
    Shell,
    Xml,
    Dockerfile,
    Make,
    Less,
    Lua,
    Hcl,
    Protobuf,
    Graphql,
    Ini,
    Fluent,
    /// Coloured by a lexer, with no tree-sitter grammar.
    Sql,
    /// FreeMarker, coloured by a lexer, or Fluent, as the text says.
    Ftl,
}

impl Grammar {
    pub fn detect(path: &str, first_line: &str) -> Option<Self> {
        let name = path.rsplit('/').next()?;
        Self::detect_name(name, first_line).or_else(|| Self::named_file(name))
    }

    /// Configuration files known by name alone. These only apply when the
    /// extension and first line name no language, so `Dockerfile.md` stays
    /// Markdown while `Dockerfile.dev` is a Dockerfile.
    fn named_file(name: &str) -> Option<Self> {
        Some(match name {
            "Dockerfile" | "Containerfile" => Self::Dockerfile,
            _ if name.starts_with("Dockerfile.") || name.starts_with("Containerfile.") => {
                Self::Dockerfile
            }
            "Makefile" | "makefile" | "GNUmakefile" => Self::Make,
            ".editorconfig" | ".gitconfig" | ".gitmodules" | "setup.cfg" => Self::Ini,
            _ => return None,
        })
    }

    fn detect_name(name: &str, first_line: &str) -> Option<Self> {
        match name {
            "Cargo.lock" | "Pipfile" | "poetry.lock" => return Some(Self::Toml),
            ".bashrc" | ".profile" | ".bash_profile" | ".zshrc" => return Some(Self::Shell),
            _ => {}
        }
        if let Some((_, ext)) = name.rsplit_once('.') {
            // Uppercase C and H are a C++ filename convention only.
            if matches!(ext, "C" | "H") {
                return Some(Self::Cpp);
            }
            if let Some(g) = Self::named(ext) {
                return Some(g);
            }
        }
        let line = first_line.trim_start_matches('\u{feff}');
        if line.starts_with("<?php") {
            return Some(Self::Php);
        }
        Self::named(interpreter(line)?)
    }

    /// Also accepts fenced code block language names.
    pub fn named(name: &str) -> Option<Self> {
        use Grammar::*;
        Some(match name.to_ascii_lowercase().as_str() {
            "rust" | "rs" => Rust,
            "typescript" | "ts" | "mts" | "cts" => Typescript,
            "tsx" => Tsx,
            "javascript" | "js" | "mjs" | "cjs" | "node" | "nodejs" => Javascript,
            "jsx" => Jsx,
            "python" | "py" | "pyw" | "pyi" => Python,
            "go" | "golang" => Go,
            "c" | "h" => C,
            "c++" | "cpp" | "hpp" | "cc" | "hh" | "cxx" | "hxx" | "ipp" | "tcc" | "inl"
            | "cppm" => Cpp,
            "java" => Java,
            "c#" | "csharp" | "cs" | "csx" => CSharp,
            "php" | "phtml" | "php8" => Php,
            "md" | "markdown" | "mdown" => Markdown,
            "json" | "jsonl" => Json,
            "toml" => Toml,
            "yaml" | "yml" => Yaml,
            "html" | "htm" => Html,
            "css" => Css,
            "shell" | "bash" | "sh" | "zsh" | "dash" | "ksh" => Shell,
            "sql" | "ddl" | "pgsql" | "plpgsql" | "postgres" | "postgresql" | "mysql"
            | "mariadb" | "tsql" | "mssql" | "plsql" => Sql,
            "xml" | "xsd" | "xsl" | "xslt" | "svg" | "csproj" | "fsproj" | "vbproj" | "props"
            | "targets" | "plist" | "resx" | "xaml" => Xml,
            "dockerfile" | "docker" | "containerfile" => Dockerfile,
            "make" | "makefile" | "mk" | "mak" => Make,
            "less" => Less,
            "lua" => Lua,
            "hcl" | "tf" | "tfvars" | "terraform" => Hcl,
            "proto" | "protobuf" => Protobuf,
            "graphql" | "gql" | "graphqls" => Graphql,
            "ini" => Ini,
            "fluent" => Fluent,
            "ftl" | "ftlh" | "ftlx" | "freemarker" => Ftl,
            _ => return None,
        })
    }

    pub fn language(self) -> Language {
        use Grammar::*;
        match self {
            Rust => tree_sitter_rust::LANGUAGE,
            Typescript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
            Tsx => tree_sitter_typescript::LANGUAGE_TSX,
            Javascript | Jsx => tree_sitter_javascript::LANGUAGE,
            Python => tree_sitter_python::LANGUAGE,
            Go => tree_sitter_go::LANGUAGE,
            C => tree_sitter_c::LANGUAGE,
            Cpp => tree_sitter_cpp::LANGUAGE,
            Java => tree_sitter_java::LANGUAGE,
            CSharp => tree_sitter_c_sharp::LANGUAGE,
            Php => tree_sitter_php::LANGUAGE_PHP,
            Markdown => tree_sitter_md::LANGUAGE,
            Json => tree_sitter_json::LANGUAGE,
            Toml => tree_sitter_toml_ng::LANGUAGE,
            Yaml => tree_sitter_yaml::LANGUAGE,
            Html => tree_sitter_html::LANGUAGE,
            Css => tree_sitter_css::LANGUAGE,
            Shell => tree_sitter_bash::LANGUAGE,
            Xml => tree_sitter_xml::LANGUAGE_XML,
            Dockerfile => tree_sitter_containerfile::LANGUAGE,
            Make => tree_sitter_make::LANGUAGE,
            Less => return tree_sitter_less::language(),
            Lua => tree_sitter_lua::LANGUAGE,
            Hcl => tree_sitter_hcl::LANGUAGE,
            Protobuf => tree_sitter_proto::LANGUAGE,
            Graphql => tree_sitter_graphql::LANGUAGE,
            Ini => tree_sitter_ini::LANGUAGE,
            Fluent => tree_sitter_fluent::LANGUAGE,
            Sql | Ftl => unreachable!("coloured by a lexer"),
        }
        .into()
    }

    /// Each arm has its own lazy query. TypeScript, C++ and Less ship only the
    /// additions to the parent grammar's query.
    pub fn highlights(self) -> &'static Query {
        use Grammar::*;
        use tree_sitter_javascript::{HIGHLIGHT_QUERY as JS, JSX_HIGHLIGHT_QUERY as JSX};
        use tree_sitter_typescript::HIGHLIGHTS_QUERY as TS;
        // The bundled query also captures bare identifiers in default values.
        // Parameters use "pattern" and named tuple elements use "name".
        let typescript = || {
            TS.replace(
                "(identifier) @variable.parameter",
                "[pattern: (identifier) name: (identifier)] @variable.parameter",
            )
        };
        // The Go grammar reads the operand of `new(T)` and `make(T)`, and the
        // `T` of a one-argument `F[T](x)`, as values, since Go 1.26 lets `new`
        // take one. They keep the type colour the previous grammar gave them.
        // `new` itself keeps @variable, as every called name does here.
        const GO: &str = r#"
(call_expression
  function: (identifier) @variable
  arguments: (argument_list . [(identifier) @type (unary_expression operand: (identifier) @type)])
  (#match? @variable "^(new|make)$"))
(call_expression
  function: (index_expression index: [(identifier) @type (unary_expression operand: (identifier) @type)])
  arguments: (argument_list . (_) .))
"#;
        // Older capture names the client does not colour.
        let make = || {
            tree_sitter_make::HIGHLIGHTS_QUERY
                .replace("@include", "@keyword")
                .replace("@exception", "@function")
        };
        macro_rules! query {
            ($($part:expr),+) => {{
                static QUERY: OnceLock<Query> = OnceLock::new();
                QUERY.get_or_init(|| Query::new(&self.language(), &[$($part),+].join("\n")).expect("bundled highlight query"))
            }};
        }
        match self {
            Rust => query!(tree_sitter_rust::HIGHLIGHTS_QUERY),
            Typescript => query!(JS, &typescript()),
            Tsx => query!(JS, JSX, &typescript()),
            Javascript | Jsx => query!(JS, JSX),
            Python => query!(tree_sitter_python::HIGHLIGHTS_QUERY),
            Go => query!(tree_sitter_go::HIGHLIGHTS_QUERY, GO),
            C => query!(tree_sitter_c::HIGHLIGHT_QUERY),
            Cpp => query!(
                tree_sitter_c::HIGHLIGHT_QUERY,
                tree_sitter_cpp::HIGHLIGHT_QUERY
            ),
            Java => query!(tree_sitter_java::HIGHLIGHTS_QUERY),
            CSharp => query!(tree_sitter_c_sharp::HIGHLIGHTS_QUERY),
            Php => query!(tree_sitter_php::HIGHLIGHTS_QUERY),
            Markdown => query!(tree_sitter_md::HIGHLIGHT_QUERY_BLOCK),
            Json => query!(tree_sitter_json::HIGHLIGHTS_QUERY),
            Toml => query!(tree_sitter_toml_ng::HIGHLIGHTS_QUERY),
            Yaml => query!(tree_sitter_yaml::HIGHLIGHTS_QUERY),
            Html => query!(tree_sitter_html::HIGHLIGHTS_QUERY),
            Css => query!(tree_sitter_css::HIGHLIGHTS_QUERY),
            Shell => query!(tree_sitter_bash::HIGHLIGHT_QUERY),
            Xml => query!(tree_sitter_xml::XML_HIGHLIGHT_QUERY),
            Dockerfile => query!(tree_sitter_containerfile::HIGHLIGHTS_QUERY),
            Make => query!(make().as_str()),
            Less => query!(
                tree_sitter_css::HIGHLIGHTS_QUERY,
                tree_sitter_less::HIGHLIGHTS_QUERY
            ),
            Lua => query!(tree_sitter_lua::HIGHLIGHTS_QUERY),
            // These two grammars ship no highlight query.
            Hcl => query!(include_str!("../queries/hcl.scm")),
            Protobuf => query!(
                tree_sitter_proto::HIGHLIGHTS_QUERY
                    .replace("@module", "@namespace")
                    .as_str()
            ),
            Graphql => query!(include_str!("../queries/graphql.scm")),
            Ini => query!(tree_sitter_ini::HIGHLIGHTS_QUERY),
            // Names are keys here, and the client leaves tags plain.
            Fluent => query!(
                tree_sitter_fluent::HIGHLIGHTS_QUERY
                    .replace("@tag", "@property")
                    .as_str()
            ),
            Sql | Ftl => unreachable!("coloured by a lexer"),
        }
    }

    pub fn check_size(source: &str) -> Result<(), Limit> {
        if source.len() > 1 << 20 || source.lines().any(|l| l.len() > 16 * 1024) {
            return Err(Limit::Size);
        }
        Ok(())
    }

    pub fn parse(self, source: &str, deadline: Instant) -> Result<Tree, Limit> {
        Self::check_size(source)?;
        let mut parser = Parser::new();
        parser
            .set_language(&self.language())
            .expect("bundled grammar ABI");
        let mut parse = |bytes: &[u8]| {
            let mut check = |_: &tree_sitter::ParseState| progress(deadline);
            parser
                .parse_with_options(
                    &mut |i, _| &bytes[i..],
                    None,
                    Some(ParseOptions::new().progress_callback(&mut check)),
                )
                .filter(|_| Instant::now() < deadline)
                .ok_or(Limit::Timeout)
        };
        let mut tree = parse(source.as_bytes())?;
        if self == Self::Rust
            && let Some((input, edit)) = rust_attributes::recover(source, &tree)
        {
            tree = parse(&input)?;
            if let Some(edit) = edit {
                tree.edit(&edit);
            }
        }
        Ok(tree)
    }
}

/// The program that the first line of a script names, without its version.
fn interpreter(line: &str) -> Option<&str> {
    let mut words = line.strip_prefix("#!")?.split_whitespace();
    let mut program = words.next()?.rsplit('/').next()?;
    if program == "env" {
        program = words
            .find(|w| !w.starts_with('-') && !w.contains('='))?
            .rsplit('/')
            .next()?;
    }
    Some(program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Limit {
    Size,
    Timeout,
    Captures,
}

fn progress(deadline: Instant) -> ControlFlow<()> {
    if Instant::now() >= deadline {
        ControlFlow::Break(())
    } else {
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_grammars() {
        for ext in "rs ts tsx js jsx py go c cpp java cs php md json toml yaml html css sh xml dockerfile mk less lua tf proto graphql ini fluent"
            .split_whitespace()
        {
            let grammar = Grammar::named(ext).unwrap();
            println!("{ext}");
            assert!(grammar.highlights().pattern_count() > 0);
        }
    }
}
pub mod navigation;
