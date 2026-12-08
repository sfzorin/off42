//! Languages of files shown as text (the Mac's `SourceLanguage` in Sources/DOC42/CodeEditor.swift): highlighting,
//! comment syntax and smart indentation. Ids, names, keywords and the extension table are the Mac's.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Plain,
    Markdown,
    Html,
    CLike,
    Hash,
    Sql,
    Json,
    Ini,
    Css,
    Lua,
}

#[derive(Debug)]
pub struct Language {
    /// Stable id ("python", "cpp", "text"): what hosts store and pass back.
    pub id: &'static str,
    /// English display name ("Python", "C++", "Plain Text").
    pub name: &'static str,
    pub family: Family,
    /// Space-separated keywords (case-sensitive; `#include`, `@objc` and similar carry their prefix).
    pub keywords: &'static str,
    /// Python/Swift/Kotlin/Scala/Dart `"""` and `'''` strings.
    pub triple_quotes: bool,
    /// JavaScript/TypeScript/Go/shell backtick strings.
    pub backticks: bool,
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Language {
    /// Everything except plain text gets highlighting, smart indentation and comment commands.
    pub fn is_code(&self) -> bool {
        self.family != Family::Plain
    }

    /// Line comment prefix for Toggle Comment; `None`: block comments only, or none.
    pub fn line_comment(&self) -> Option<&'static str> {
        match self.family {
            Family::CLike => Some("//"),
            Family::Hash => Some("#"),
            Family::Sql | Family::Lua => Some("--"),
            Family::Ini => Some(if self.id == "ini" { ";" } else { "#" }),
            Family::Plain | Family::Markdown | Family::Html | Family::Json | Family::Css => None,
        }
    }

    pub fn block_comment(&self) -> Option<(&'static str, &'static str)> {
        match self.family {
            Family::Markdown | Family::Html => Some(("<!--", "-->")),
            Family::Css => Some(("/*", "*/")),
            _ => None,
        }
    }

    /// A line ending with one of these opens a block: the next line is indented one more step.
    pub fn opens_block(&self) -> &'static [char] {
        match self.family {
            Family::Plain | Family::Markdown => &[],
            Family::Hash if self.id == "python" || self.id == "yaml" => &[':', '{', '[', '('],
            _ => &['{', '[', '('],
        }
    }

    pub fn is_keyword(&self, word: &str) -> bool {
        self.keywords.split(' ').any(|k| k == word)
    }

    /// The language with this id; plain text for an unknown id.
    pub fn named(id: &str) -> &'static Language {
        LANGUAGES.iter().find(|l| l.id == id).unwrap_or(&LANGUAGES[0])
    }

    pub fn plain() -> &'static Language {
        &LANGUAGES[0]
    }

    /// All languages in menu order (plain text first).
    pub fn all() -> &'static [Language] {
        LANGUAGES
    }
}

const fn lang(id: &'static str, name: &'static str, family: Family, keywords: &'static str, triple_quotes: bool, backticks: bool) -> Language {
    Language { id, name, family, keywords, triple_quotes, backticks }
}

macro_rules! c_keywords { () => { "auto break case char const continue default do double else enum extern float for goto if inline int long register restrict return short signed sizeof static struct switch typedef union unsigned void volatile while bool true false NULL nullptr #include #define #ifdef #ifndef #endif #if #else #elif #pragma #import" }; }
macro_rules! cpp_keywords { () => { concat!(c_keywords!(), " class namespace template typename public private protected virtual override final new delete this throw try catch using operator friend constexpr noexcept static_cast dynamic_cast reinterpret_cast const_cast decltype explicit mutable nil YES NO self super @interface @implementation @end @property @protocol @selector id instancetype") }; }

static LANGUAGES: &[Language] = &[
    lang("text", "Plain Text", Family::Plain, "", false, false),
    lang("markdown", "Markdown", Family::Markdown, "", false, false),
    lang("html", "HTML", Family::Html, "", false, false),
    lang("xml", "XML", Family::Html, "", false, false),
    lang("swift", "Swift", Family::CLike, "associatedtype class deinit enum extension fileprivate func import init inout internal let open operator private precedencegroup protocol public rethrows static struct subscript typealias var break case catch continue default defer do else fallthrough for guard if in repeat return throw switch where while as Any false is nil self Self super throws true try async await actor some any weak unowned lazy final override mutating nonmutating convenience required get set willSet didSet @objc @MainActor @escaping @discardableResult", true, false),
    lang("c", "C", Family::CLike, c_keywords!(), false, false),
    lang("cpp", "C++", Family::CLike, cpp_keywords!(), false, false),
    lang("objc", "Objective-C", Family::CLike, cpp_keywords!(), false, false),
    lang("csharp", "C#", Family::CLike, "abstract as base bool break byte case catch char checked class const continue decimal default delegate do double else enum event explicit extern false finally fixed float for foreach goto if implicit in int interface internal is lock long namespace new null object operator out override params private protected public readonly ref return sbyte sealed short sizeof stackalloc static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using var virtual void volatile while async await get set record init", false, false),
    lang("java", "Java", Family::CLike, "abstract assert boolean break byte case catch char class const continue default do double else enum extends final finally float for goto if implements import instanceof int interface long native new package private protected public return short static strictfp super switch synchronized this throw throws transient try void volatile while true false null var record sealed permits yield", false, false),
    lang("kotlin", "Kotlin", Family::CLike, "as break class continue do else false for fun if in interface is null object package return super this throw true try typealias typeof val var when while by catch constructor delegate dynamic field file finally get import init param property receiver set setparam where actual abstract annotation companion const crossinline data enum expect external final infix inline inner internal lateinit noinline open operator out override private protected public reified sealed suspend tailrec vararg", true, false),
    lang("scala", "Scala", Family::CLike, "abstract case catch class def do else extends false final finally for forSome if implicit import lazy match new null object override package private protected return sealed super this throw trait try true type val var while with yield given using enum then", true, false),
    lang("javascript", "JavaScript", Family::CLike, "async await break case catch class const continue debugger default delete do else export extends false finally for from function if import in instanceof let new null of return static super switch this throw true try typeof undefined var void while with yield", false, true),
    lang("typescript", "TypeScript", Family::CLike, "abstract any as async await boolean break case catch class const constructor continue debugger declare default delete do else enum export extends false finally for from function get if implements import in infer instanceof interface is keyof let module namespace never new null number object of private protected public readonly return set static string super switch symbol this throw true try type typeof undefined unique unknown var void while with yield satisfies", false, true),
    lang("go", "Go", Family::CLike, "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var true false nil iota", false, true),
    lang("rust", "Rust", Family::CLike, "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while macro_rules", false, false),
    lang("dart", "Dart", Family::CLike, "abstract as assert async await break case catch class const continue default deferred do dynamic else enum export extends extension external factory false final finally for get if implements import in is late library mixin new null on operator part required rethrow return set static super switch this throw true try typedef var void while with yield", true, false),
    lang("php", "PHP", Family::CLike, "abstract and array as break callable case catch class clone const continue declare default do echo else elseif empty enddeclare endfor endforeach endif endswitch endwhile extends final finally fn for foreach function global goto if implements include include_once instanceof insteadof interface isset list match namespace new or print private protected public readonly require require_once return static switch throw trait try unset use var while xor yield true false null", false, false),
    lang("python", "Python", Family::Hash, "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case self", true, false),
    lang("ruby", "Ruby", Family::Hash, "BEGIN END alias and begin break case class def defined? do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield require attr_accessor attr_reader private protected public", false, false),
    lang("perl", "Perl", Family::Hash, "my our local sub if elsif else unless while until for foreach last next redo return use require package do eval die print", false, false),
    lang("r", "R", Family::Hash, "if else repeat while function for in next break TRUE FALSE NULL Inf NaN NA library return", false, false),
    lang("shell", "Shell", Family::Hash, "if then else elif fi case esac for select while until do done in function time return exit export local readonly declare set unset shift source echo cd", false, true),
    lang("powershell", "PowerShell", Family::Hash, "begin break catch class continue data do dynamicparam else elseif end exit filter finally for foreach from function if in param process return switch throw trap try until while", false, false),
    lang("makefile", "Makefile", Family::Hash, "ifeq ifneq ifdef ifndef else endif include define endef export override .PHONY", false, false),
    lang("dockerfile", "Dockerfile", Family::Hash, "FROM RUN CMD LABEL EXPOSE ENV ADD COPY ENTRYPOINT VOLUME USER WORKDIR ARG ONBUILD STOPSIGNAL HEALTHCHECK SHELL AS", false, false),
    lang("yaml", "YAML", Family::Hash, "true false null yes no on off", false, false),
    lang("toml", "TOML", Family::Ini, "true false", false, false),
    lang("ini", "INI", Family::Ini, "true false yes no on off", false, false),
    lang("json", "JSON", Family::Json, "true false null", false, false),
    lang("css", "CSS", Family::Css, "@media @import @font-face @keyframes @supports !important", false, false),
    lang("sql", "SQL", Family::Sql, "select from where insert into values update set delete create table index view drop alter add column primary key foreign references join inner left right outer full on as and or not null is in between like order by group having limit offset union all distinct case when then else end begin commit rollback transaction default unique check exists SELECT FROM WHERE INSERT INTO VALUES UPDATE SET DELETE CREATE TABLE INDEX VIEW DROP ALTER ADD COLUMN PRIMARY KEY FOREIGN REFERENCES JOIN INNER LEFT RIGHT OUTER FULL ON AS AND OR NOT NULL IS IN BETWEEN LIKE ORDER BY GROUP HAVING LIMIT OFFSET UNION ALL DISTINCT CASE WHEN THEN ELSE END BEGIN COMMIT ROLLBACK TRANSACTION DEFAULT UNIQUE CHECK EXISTS", false, false),
    lang("lua", "Lua", Family::Lua, "and break do else elseif end false for function goto if in local nil not or repeat return then true until while", false, false),
];

fn extension_language(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "swift" => "swift",
        "c" => "c",
        "h" => "c",
        "cc" => "cpp",
        "cpp" => "cpp",
        "cxx" => "cpp",
        "hpp" => "cpp",
        "hh" => "cpp",
        "hxx" => "cpp",
        "ino" => "cpp",
        "m" => "objc",
        "mm" => "objc",
        "cs" => "csharp",
        "java" => "java",
        "groovy" => "java",
        "gradle" => "java",
        "kt" => "kotlin",
        "kts" => "kotlin",
        "scala" => "scala",
        "sc" => "scala",
        "js" => "javascript",
        "mjs" => "javascript",
        "cjs" => "javascript",
        "jsx" => "javascript",
        "ts" => "typescript",
        "tsx" => "typescript",
        "mts" => "typescript",
        "cts" => "typescript",
        "go" => "go",
        "rs" => "rust",
        "dart" => "dart",
        "php" => "php",
        "py" => "python",
        "pyw" => "python",
        "pyi" => "python",
        "rb" => "ruby",
        "rake" => "ruby",
        "gemspec" => "ruby",
        "pl" => "perl",
        "pm" => "perl",
        "r" => "r",
        "sh" => "shell",
        "bash" => "shell",
        "zsh" => "shell",
        "ksh" => "shell",
        "fish" => "shell",
        "command" => "shell",
        "ps1" => "powershell",
        "psm1" => "powershell",
        "mk" => "makefile",
        "yaml" => "yaml",
        "yml" => "yaml",
        "toml" => "toml",
        "ini" => "ini",
        "cfg" => "ini",
        "conf" => "ini",
        "properties" => "ini",
        "env" => "ini",
        "editorconfig" => "ini",
        "gitconfig" => "ini",
        "json" => "json",
        "jsonc" => "json",
        "geojson" => "json",
        "webmanifest" => "json",
        "css" => "css",
        "scss" => "css",
        "less" => "css",
        "sql" => "sql",
        "lua" => "lua",
        "xml" => "xml",
        "plist" => "xml",
        "svg" => "xml",
        "xsd" => "xml",
        "xsl" => "xml",
        "xslt" => "xml",
        "csproj" => "xml",
        "xib" => "xml",
        "storyboard" => "xml",
        "vue" => "html",
        "svelte" => "html",
        "md" => "markdown",
        "markdown" => "markdown",
        "htm" => "html",
        "html" => "html",
        "xhtml" => "html",
        _ => return None,
    })
}

/// Last path component (either separator) of a file name or path.
fn base_name(file_name: &str) -> &str {
    file_name.rsplit(['/', '\\']).next().unwrap_or(file_name)
}

/// The language a file name says, if it names one (extension, or a well-known name such as `Makefile` or
/// `.bashrc`). Hosts use this to open a file in the text editor rather than as a rich document.
pub fn language_for_file_name(file_name: &str) -> Option<&'static Language> {
    let lower = base_name(file_name).to_lowercase();
    // As NSString.pathExtension: none for ".bashrc" or "x.".
    let ext = match lower.rfind('.') {
        Some(0) | None => "",
        Some(i) => &lower[i + 1..],
    };
    if let Some(id) = extension_language(ext) {
        return Some(Language::named(id));
    }
    let id = if lower == "makefile" || lower == "gnumakefile" {
        "makefile"
    } else if lower == "dockerfile" || lower.starts_with("dockerfile.") {
        "dockerfile"
    } else if [".gitignore", ".gitattributes", ".dockerignore", ".npmrc", ".env"].contains(&lower.as_str()) || lower.starts_with(".env.") {
        "ini"
    } else if [".bashrc", ".zshrc", ".profile", ".bash_profile", ".zprofile"].contains(&lower.as_str()) {
        "shell"
    } else {
        return None;
    };
    Some(Language::named(id))
}

/// From the file name, then a `#!` line; plain text otherwise. A `.txt` (or any unknown) name falls through to `#!`.
pub fn detect(file_name: Option<&str>, text: &str) -> &'static Language {
    if let Some(l) = file_name.and_then(language_for_file_name) {
        return l;
    }
    if text.starts_with("#!") {
        let line = text.split('\n').next().unwrap_or("");
        for (needle, id) in [("python", "python"), ("node", "javascript"), ("ruby", "ruby"), ("perl", "perl"), ("sh", "shell")] {
            if line.contains(needle) {
                return Language::named(id);
            }
        }
    }
    Language::plain()
}
