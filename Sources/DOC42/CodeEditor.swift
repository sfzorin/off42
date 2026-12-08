import AppKit
import Shared

/// Language of a file shown as text: picks highlighting, comment syntax and smart indentation.
/// Markdown and HTML use the markup highlighter; plain text has none.
struct SourceLanguage: Equatable {
    enum Family: Equatable { case plain, markdown, html, cLike, hash, sql, json, ini, css, lua }

    let id: String
    let name: String
    let family: Family
    let keywords: Set<String>
    /// Extra string syntax: Python/Swift triple quotes, JS/Go/shell backticks.
    let tripleQuotes: Bool
    let backticks: Bool

    init(_ id: String, _ name: String, _ family: Family, keywords: String = "", tripleQuotes: Bool = false, backticks: Bool = false) {
        self.id = id
        self.name = name
        self.family = family
        self.keywords = Set(keywords.split(separator: " ").map(String.init))
        self.tripleQuotes = tripleQuotes
        self.backticks = backticks
    }

    static func == (a: SourceLanguage, b: SourceLanguage) -> Bool { a.id == b.id }

    var isCode: Bool { family != .plain }

    /// Line comment prefix for Toggle Comment; nil: block comments only (or none).
    var lineComment: String? {
        switch family {
        case .cLike: return "//"
        case .hash: return "#"
        case .sql, .lua: return "--"
        case .ini: return id == "ini" ? ";" : "#"
        case .plain, .markdown, .html, .json, .css: return nil
        }
    }

    var blockComment: (String, String)? {
        switch family {
        case .markdown, .html: return ("<!--", "-->")
        case .css: return ("/*", "*/")
        default: return nil
        }
    }

    /// Lines ending with one of these open a block: the next line is indented one more step.
    var opensBlock: Set<Character> {
        switch family {
        case .plain, .markdown: return []
        case .hash: return id == "python" || id == "yaml" ? [":", "{", "[", "("] : ["{", "[", "("]
        default: return ["{", "[", "("]
        }
    }

    static let plain = SourceLanguage("text", "Plain Text", .plain)
    static let markdown = SourceLanguage("markdown", "Markdown", .markdown)
    static let html = SourceLanguage("html", "HTML", .html)
    static let xml = SourceLanguage("xml", "XML", .html)

    private static let cKeywords = "auto break case char const continue default do double else enum extern float for goto if inline int long register restrict return short signed sizeof static struct switch typedef union unsigned void volatile while bool true false NULL nullptr #include #define #ifdef #ifndef #endif #if #else #elif #pragma #import"
    private static let cppKeywords = cKeywords + " class namespace template typename public private protected virtual override final new delete this throw try catch using operator friend constexpr noexcept static_cast dynamic_cast reinterpret_cast const_cast decltype explicit mutable nil YES NO self super @interface @implementation @end @property @protocol @selector id instancetype"
    static let all: [SourceLanguage] = [
        plain, markdown, html, xml,
        SourceLanguage("swift", "Swift", .cLike, keywords: "associatedtype class deinit enum extension fileprivate func import init inout internal let open operator private precedencegroup protocol public rethrows static struct subscript typealias var break case catch continue default defer do else fallthrough for guard if in repeat return throw switch where while as Any false is nil self Self super throws true try async await actor some any weak unowned lazy final override mutating nonmutating convenience required get set willSet didSet @objc @MainActor @escaping @discardableResult", tripleQuotes: true),
        SourceLanguage("c", "C", .cLike, keywords: cKeywords),
        SourceLanguage("cpp", "C++", .cLike, keywords: cppKeywords),
        SourceLanguage("objc", "Objective-C", .cLike, keywords: cppKeywords),
        SourceLanguage("csharp", "C#", .cLike, keywords: "abstract as base bool break byte case catch char checked class const continue decimal default delegate do double else enum event explicit extern false finally fixed float for foreach goto if implicit in int interface internal is lock long namespace new null object operator out override params private protected public readonly ref return sbyte sealed short sizeof stackalloc static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using var virtual void volatile while async await get set record init"),
        SourceLanguage("java", "Java", .cLike, keywords: "abstract assert boolean break byte case catch char class const continue default do double else enum extends final finally float for goto if implements import instanceof int interface long native new package private protected public return short static strictfp super switch synchronized this throw throws transient try void volatile while true false null var record sealed permits yield"),
        SourceLanguage("kotlin", "Kotlin", .cLike, keywords: "as break class continue do else false for fun if in interface is null object package return super this throw true try typealias typeof val var when while by catch constructor delegate dynamic field file finally get import init param property receiver set setparam where actual abstract annotation companion const crossinline data enum expect external final infix inline inner internal lateinit noinline open operator out override private protected public reified sealed suspend tailrec vararg", tripleQuotes: true),
        SourceLanguage("scala", "Scala", .cLike, keywords: "abstract case catch class def do else extends false final finally for forSome if implicit import lazy match new null object override package private protected return sealed super this throw trait try true type val var while with yield given using enum then", tripleQuotes: true),
        SourceLanguage("javascript", "JavaScript", .cLike, keywords: "async await break case catch class const continue debugger default delete do else export extends false finally for from function if import in instanceof let new null of return static super switch this throw true try typeof undefined var void while with yield", backticks: true),
        SourceLanguage("typescript", "TypeScript", .cLike, keywords: "abstract any as async await boolean break case catch class const constructor continue debugger declare default delete do else enum export extends false finally for from function get if implements import in infer instanceof interface is keyof let module namespace never new null number object of private protected public readonly return set static string super switch symbol this throw true try type typeof undefined unique unknown var void while with yield satisfies", backticks: true),
        SourceLanguage("go", "Go", .cLike, keywords: "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var true false nil iota", backticks: true),
        SourceLanguage("rust", "Rust", .cLike, keywords: "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while macro_rules"),
        SourceLanguage("dart", "Dart", .cLike, keywords: "abstract as assert async await break case catch class const continue default deferred do dynamic else enum export extends extension external factory false final finally for get if implements import in is late library mixin new null on operator part required rethrow return set static super switch this throw true try typedef var void while with yield", tripleQuotes: true),
        SourceLanguage("php", "PHP", .cLike, keywords: "abstract and array as break callable case catch class clone const continue declare default do echo else elseif empty enddeclare endfor endforeach endif endswitch endwhile extends final finally fn for foreach function global goto if implements include include_once instanceof insteadof interface isset list match namespace new or print private protected public readonly require require_once return static switch throw trait try unset use var while xor yield true false null"),
        SourceLanguage("python", "Python", .hash, keywords: "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case self", tripleQuotes: true),
        SourceLanguage("ruby", "Ruby", .hash, keywords: "BEGIN END alias and begin break case class def defined? do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield require attr_accessor attr_reader private protected public"),
        SourceLanguage("perl", "Perl", .hash, keywords: "my our local sub if elsif else unless while until for foreach last next redo return use require package do eval die print"),
        SourceLanguage("r", "R", .hash, keywords: "if else repeat while function for in next break TRUE FALSE NULL Inf NaN NA library return"),
        SourceLanguage("shell", "Shell", .hash, keywords: "if then else elif fi case esac for select while until do done in function time return exit export local readonly declare set unset shift source echo cd", backticks: true),
        SourceLanguage("powershell", "PowerShell", .hash, keywords: "begin break catch class continue data do dynamicparam else elseif end exit filter finally for foreach from function if in param process return switch throw trap try until while"),
        SourceLanguage("makefile", "Makefile", .hash, keywords: "ifeq ifneq ifdef ifndef else endif include define endef export override .PHONY"),
        SourceLanguage("dockerfile", "Dockerfile", .hash, keywords: "FROM RUN CMD LABEL EXPOSE ENV ADD COPY ENTRYPOINT VOLUME USER WORKDIR ARG ONBUILD STOPSIGNAL HEALTHCHECK SHELL AS"),
        SourceLanguage("yaml", "YAML", .hash, keywords: "true false null yes no on off"),
        SourceLanguage("toml", "TOML", .ini, keywords: "true false"),
        SourceLanguage("ini", "INI", .ini, keywords: "true false yes no on off"),
        SourceLanguage("json", "JSON", .json, keywords: "true false null"),
        SourceLanguage("css", "CSS", .css, keywords: "@media @import @font-face @keyframes @supports !important"),
        SourceLanguage("sql", "SQL", .sql, keywords: "select from where insert into values update set delete create table index view drop alter add column primary key foreign references join inner left right outer full on as and or not null is in between like order by group having limit offset union all distinct case when then else end begin commit rollback transaction default unique check exists SELECT FROM WHERE INSERT INTO VALUES UPDATE SET DELETE CREATE TABLE INDEX VIEW DROP ALTER ADD COLUMN PRIMARY KEY FOREIGN REFERENCES JOIN INNER LEFT RIGHT OUTER FULL ON AS AND OR NOT NULL IS IN BETWEEN LIKE ORDER BY GROUP HAVING LIMIT OFFSET UNION ALL DISTINCT CASE WHEN THEN ELSE END BEGIN COMMIT ROLLBACK TRANSACTION DEFAULT UNIQUE CHECK EXISTS"),
        SourceLanguage("lua", "Lua", .lua, keywords: "and break do else elseif end false for function goto if in local nil not or repeat return then true until while"),
    ]

    static func named(_ id: String) -> SourceLanguage { all.first { $0.id == id } ?? plain }

    private static let extensions: [String: String] = [
        "swift": "swift", "c": "c", "h": "c", "cc": "cpp", "cpp": "cpp", "cxx": "cpp", "hpp": "cpp", "hh": "cpp", "hxx": "cpp", "ino": "cpp",
        "m": "objc", "mm": "objc", "cs": "csharp", "java": "java", "groovy": "java", "gradle": "java", "kt": "kotlin", "kts": "kotlin",
        "scala": "scala", "sc": "scala", "js": "javascript", "mjs": "javascript", "cjs": "javascript", "jsx": "javascript",
        "ts": "typescript", "tsx": "typescript", "mts": "typescript", "cts": "typescript", "go": "go", "rs": "rust", "dart": "dart",
        "php": "php", "py": "python", "pyw": "python", "pyi": "python", "rb": "ruby", "rake": "ruby", "gemspec": "ruby",
        "pl": "perl", "pm": "perl", "r": "r", "sh": "shell", "bash": "shell", "zsh": "shell", "ksh": "shell", "fish": "shell",
        "command": "shell", "ps1": "powershell", "psm1": "powershell", "mk": "makefile", "yaml": "yaml", "yml": "yaml",
        "toml": "toml", "ini": "ini", "cfg": "ini", "conf": "ini", "properties": "ini", "env": "ini", "editorconfig": "ini",
        "gitconfig": "ini", "json": "json", "jsonc": "json", "geojson": "json", "webmanifest": "json", "css": "css", "scss": "css",
        "less": "css", "sql": "sql", "lua": "lua", "xml": "xml", "plist": "xml", "svg": "xml", "xsd": "xml", "xsl": "xml",
        "xslt": "xml", "csproj": "xml", "xib": "xml", "storyboard": "xml", "vue": "html", "svelte": "html",
        "md": "markdown", "markdown": "markdown", "htm": "html", "html": "html", "xhtml": "html",
    ]

    /// From the file name, then a `#!` line; plain text otherwise.
    static func detect(fileName: String?, text: String) -> SourceLanguage {
        if let fileName {
            let lower = fileName.lowercased()
            let ext = (lower as NSString).pathExtension
            if let id = extensions[ext] { return named(id) }
            if lower == "makefile" || lower == "gnumakefile" { return named("makefile") }
            if lower == "dockerfile" || lower.hasPrefix("dockerfile.") { return named("dockerfile") }
            if [".gitignore", ".gitattributes", ".dockerignore", ".npmrc", ".env"].contains(lower) || lower.hasPrefix(".env.") { return named("ini") }
            if [".bashrc", ".zshrc", ".profile", ".bash_profile", ".zprofile"].contains(lower) { return named("shell") }
        }
        if text.hasPrefix("#!") {
            let line = text.prefix { $0 != "\n" }
            for (needle, id) in [("python", "python"), ("node", "javascript"), ("ruby", "ruby"), ("perl", "perl"), ("sh", "shell")]
            where line.contains(needle) { return named(id) }
        }
        return plain
    }
}

// MARK: - Highlighting

enum SourceHighlighter {
    private static var cache: [String: NSRegularExpression] = [:]

    /// One pass over comments, strings, keys/annotations, numbers and words (group order: `groups(for:)`).
    private static func pattern(for l: SourceLanguage) -> NSRegularExpression? {
        if let r = cache[l.id] { return r }
        var comment: [String] = [], string: [String] = []
        var extra = "(?!)"
        let dq = #""(?:\\.|[^"\\\n])*"?"#, sq = #"'(?:\\.|[^'\\\n])*'?"#
        switch l.family {
        case .plain, .markdown, .html: return nil
        case .cLike:
            comment = [#"//[^\n]*"#, #"/\*[\s\S]*?(?:\*/|\z)"#]
            string = l.id == "rust" ? [dq, #"'(?:\\.|[^'\\\n])'"#] : [dq, sq]
            extra = l.id == "c" || l.id == "cpp" || l.id == "objc" ? #"^[ \t]*#[ \t]*\w+|@\w+"# : #"@\w+"#
        case .hash:
            comment = [#"#[^\n]*"#]
            string = [dq, sq]
            if l.id == "yaml" { extra = #"^[ \t-]*[\w.\-\"' ]+?(?=:(?:\s|$))"#; string = [dq, sq] }
            if l.id == "python" { extra = #"@[\w.]+"# }
            if l.id == "shell" { extra = #"\$\{?[\w@#?*!$-]+\}?"# }
        case .sql: comment = [#"--[^\n]*"#, #"/\*[\s\S]*?(?:\*/|\z)"#]; string = [sq, dq]
        case .lua: comment = [#"--\[\[[\s\S]*?(?:\]\]|\z)"#, #"--[^\n]*"#]; string = [dq, sq]
        case .json: comment = [#"//[^\n]*"#]; string = [dq]; extra = #""(?:\\.|[^"\\\n])*"(?=\s*:)"#
        case .ini: comment = [#"^[ \t]*[#;][^\n]*"#]; string = [dq, sq]; extra = #"^[ \t]*\[[^\]\n]*\]|^[ \t]*[\w.\-]+(?=[ \t]*[=:])"#
        case .css: comment = [#"/\*[\s\S]*?(?:\*/|\z)"#]; string = [dq, sq]; extra = #"#[0-9A-Fa-f]{3,8}\b|[\w-]+(?=\s*:[^{]*;)"#
        }
        if l.tripleQuotes { string.insert(#""""[\s\S]*?(?:"""|\z)|'''[\s\S]*?(?:'''|\z)"#, at: 0) }
        if l.backticks { string.insert(#"`(?:\\.|[^`\\])*`?"#, at: 0) }
        // Keys, sections and annotations are tried before plain words; JSON keys even before strings.
        let comments = "(" + comment.joined(separator: "|") + ")"
        let strings = "(" + string.joined(separator: "|") + ")"
        let extras = "(" + extra + ")"
        let numbers = #"(\b(?:0[xX][0-9A-Fa-f_]+|0[bB][01_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)\b)"#
        let words = #"([@#]?[A-Za-z_][\w?]*)"#
        let ordered = l.family == .json ? [extras, comments, strings, numbers, words] : [comments, strings, extras, numbers, words]
        let r = try? NSRegularExpression(pattern: ordered.joined(separator: "|"), options: [.anchorsMatchLines])
        cache[l.id] = r
        return r
    }

    static let commentColor = NSColor.systemGray
    static let stringColor = NSColor.systemRed
    static let numberColor = NSColor.systemBlue
    static let keywordColor = NSColor.systemPink
    static let keyColor = NSColor.systemTeal

    /// Colours `range` (whole lines) of `s`; attributes only, so typing, undo and the file are unaffected.
    static func highlight(_ s: NSTextStorage, language: SourceLanguage, font: NSFont, range: NSRange? = nil) {
        let all = NSRange(location: 0, length: s.length)
        switch language.family {
        case .markdown: MarkupHighlighter.highlight(s, kind: .markdown, font: font); return
        case .html: MarkupHighlighter.highlight(s, kind: .html, font: font); return
        default: break
        }
        let target = range ?? all
        s.setAttributes([.font: font, .foregroundColor: NSColor.labelColor], range: target)
        if language.family == .plain { return }
        guard s.length < 2_000_000, let rx = pattern(for: language) else { return }
        let bold = NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask)
        // Capture groups in pattern order: comment, string, key, number, word (JSON: key first).
        let (comment, string, key, number, word) = language.family == .json ? (2, 3, 1, 4, 5) : (1, 2, 3, 4, 5)
        let text = s.string
        rx.enumerateMatches(in: text, range: target) { m, _, _ in
            guard let m else { return }
            func g(_ i: Int) -> NSRange { m.range(at: i) }
            if g(comment).location != NSNotFound { s.addAttribute(.foregroundColor, value: commentColor, range: g(comment)) }
            else if g(string).location != NSNotFound { s.addAttribute(.foregroundColor, value: stringColor, range: g(string)) }
            else if g(key).location != NSNotFound { s.addAttribute(.foregroundColor, value: keyColor, range: g(key)) }
            else if g(number).location != NSNotFound { s.addAttribute(.foregroundColor, value: numberColor, range: g(number)) }
            else if g(word).location != NSNotFound {
                let token = (text as NSString).substring(with: g(word))
                if language.keywords.contains(token) {
                    s.addAttributes([.foregroundColor: keywordColor, .font: bold], range: g(word))
                }
            }
        }
    }
}

// MARK: - Text view

/// Text view of the text/markup pane: auto-indent, Tab/⇧Tab on lines, comments, current line.
final class CodeTextView: NSTextView {
    var language = SourceLanguage.plain
    /// Line ending typed by Return: the file's own.
    var newline = "\n"
    /// One indentation step: a tab or the file's spaces.
    var indentUnit = "\t"

    override func drawBackground(in rect: NSRect) {
        super.drawBackground(in: rect)
        guard let lm = layoutManager, let tc = textContainer, selectedRange().length == 0 else { return }
        let ns = string as NSString
        let caret = min(selectedRange().location, ns.length)
        var line: NSRect
        if caret == ns.length, lm.extraLineFragmentTextContainer != nil, ns.length == 0 || ns.character(at: ns.length - 1) == 10 {
            line = lm.extraLineFragmentRect
        } else {
            let para = ns.lineRange(for: NSRange(location: caret, length: 0))
            let glyphs = lm.glyphRange(forCharacterRange: para, actualCharacterRange: nil)
            line = lm.boundingRect(forGlyphRange: glyphs, in: tc)
        }
        line.origin.x = 0
        line.size.width = bounds.width
        line.origin.y += textContainerOrigin.y
        NSColor.controlAccentColor.withAlphaComponent(0.07).setFill()
        line.intersection(rect).fill()
    }

    override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        needsDisplay = true   // current line follows the caret
    }

    /// Range of whole lines covered by the selection (a selection ending at a line start excludes that line).
    var selectedLines: NSRange {
        let ns = string as NSString
        var r = selectedRange()
        if r.length > 0, NSMaxRange(r) > r.location, NSMaxRange(r) <= ns.length,
           ns.character(at: NSMaxRange(r) - 1) == 10 { r.length -= 1 }
        return ns.lineRange(for: r)
    }

    /// Replaces `range` as one undoable edit and selects `select` (relative to the new text) afterwards.
    func replace(_ range: NSRange, with text: String, select: NSRange?, action: String) {
        guard shouldChangeText(in: range, replacementString: text), let storage = textStorage else { return }
        storage.replaceCharacters(in: range, with: text)
        didChangeText()
        undoManager?.setActionName(action)
        if let select { setSelectedRange(select) }
    }

    func leadingWhitespace(ofLineAt location: Int) -> String {
        let ns = string as NSString
        let line = ns.lineRange(for: NSRange(location: min(location, ns.length), length: 0))
        return String(ns.substring(with: line).prefix { $0 == " " || $0 == "\t" })
    }

    override func insertNewline(_ sender: Any?) {
        guard language.isCode, !hasMarkedText() else { insertText(newline, replacementRange: selectedRange()); return }
        let ns = string as NSString
        let r = selectedRange()
        let lineStart = ns.lineRange(for: NSRange(location: r.location, length: 0)).location
        let before = ns.substring(with: NSRange(location: lineStart, length: r.location - lineStart))
        var indent = String(before.prefix { $0 == " " || $0 == "\t" })
        let last = before.trimmingCharacters(in: .whitespaces).last
        let next = NSMaxRange(r) < ns.length ? Character(UnicodeScalar(ns.character(at: NSMaxRange(r))) ?? " ") : nil
        if let last, language.opensBlock.contains(last) {
            let closing: [Character: Character] = ["{": "}", "[": "]", "(": ")"]
            let base = indent
            indent += indentUnit
            if let close = closing[last], next == close {
                let text = newline + indent + newline + base
                let caret = r.location + (newline + indent as NSString).length
                replace(r, with: text, select: NSRange(location: caret, length: 0), action: L("Typing"))
                return
            }
        }
        insertText(newline + indent, replacementRange: r)
    }

    override func insertTab(_ sender: Any?) {
        let ns = string as NSString
        let r = selectedRange()
        if r.length > 0, ns.substring(with: r).contains("\n") { shiftLines(right: true); return }
        insertText(indentUnit, replacementRange: r)
    }

    override func insertBacktab(_ sender: Any?) { shiftLines(right: false) }

    /// Indents or outdents every selected line by one step.
    func shiftLines(right: Bool) {
        let ns = string as NSString
        let lines = selectedLines
        let text = ns.substring(with: lines)
        // Markup sources keep CRLF: split on the file's own line break so no line carries a stray CR.
        let nl = newline
        var parts = text.components(separatedBy: nl)
        // The empty last line of a file is one empty part, not a line followed by a break.
        let trailing = parts.count > 1 && parts.last == ""
        if trailing { parts.removeLast() }
        let width = indentUnit == "\t" ? 4 : indentUnit.count
        parts = parts.map { line in
            if right { return line.trimmingCharacters(in: .whitespaces).isEmpty ? line : indentUnit + line }
            if line.hasPrefix("\t") { return String(line.dropFirst()) }
            let spaces = line.prefix { $0 == " " }.count
            return String(line.dropFirst(min(spaces, width)))
        }
        let result = parts.joined(separator: nl) + (trailing ? nl : "")
        guard result != text else { return }
        replace(lines, with: result, select: NSRange(location: lines.location, length: (result as NSString).length - (trailing ? (nl as NSString).length : 0)),
                action: right ? L("Shift Right") : L("Shift Left"))
    }

    /// Comments the selected lines out, or back in when they all are comments.
    func toggleComment() {
        let ns = string as NSString
        let lines = selectedLines
        let text = ns.substring(with: lines)
        let nl = newline
        var parts = text.components(separatedBy: nl)
        let trailing = parts.count > 1 && parts.last == ""
        if trailing { parts.removeLast() }
        let result: String
        if let prefix = language.lineComment {
            let content = parts.filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
            let commented = !content.isEmpty && content.allSatisfy { $0.trimmingCharacters(in: .whitespaces).hasPrefix(prefix) }
            let indent = content.map { $0.prefix { $0 == " " || $0 == "\t" }.count }.min() ?? 0
            parts = parts.map { line in
                if line.trimmingCharacters(in: .whitespaces).isEmpty { return line }
                if commented {
                    guard let at = line.range(of: prefix) else { return line }
                    var rest = line[at.upperBound...]
                    if rest.hasPrefix(" ") { rest = rest.dropFirst() }
                    return String(line[..<at.lowerBound]) + rest
                }
                let i = line.index(line.startIndex, offsetBy: indent)
                return String(line[..<i]) + prefix + " " + line[i...]
            }
            result = parts.joined(separator: nl)
        } else if let (open, close) = language.blockComment {
            let body = parts.joined(separator: nl)
            let trimmed = body.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix(open), trimmed.hasSuffix(close), trimmed.count >= open.count + close.count {
                var inner = String(trimmed.dropFirst(open.count).dropLast(close.count))
                if inner.hasPrefix(" ") { inner.removeFirst() }
                if inner.hasSuffix(" ") { inner.removeLast() }
                let lead = String(body.prefix { $0 == " " || $0 == "\t" })
                result = lead + inner
            } else {
                result = open + " " + body + " " + close
            }
        } else { NSSound.beep(); return }
        let full = result + (trailing ? nl : "")
        guard full != text else { return }
        replace(lines, with: full, select: NSRange(location: lines.location, length: (result as NSString).length), action: L("Toggle Comment"))
    }

    /// Indentation step used by the file: tabs, else the smallest common space indent (2 or 4).
    static func indentUnit(for text: String, language: SourceLanguage) -> String {
        var tabs = 0, spaces = 0, smallest = Int.max, common = 0
        func gcd(_ a: Int, _ b: Int) -> Int { b == 0 ? a : gcd(b, a % b) }
        for line in text.split(separator: "\n", omittingEmptySubsequences: true).prefix(2000) {
            if line.hasPrefix("\t") { tabs += 1; continue }
            let n = line.prefix { $0 == " " }.count
            // " * text" and " */" continue a doc comment; their single space is alignment, not an indent step.
            guard n > 0, n < line.count, line.dropFirst(n).first != "*" else { continue }
            spaces += 1
            smallest = min(smallest, n)
            common = gcd(common, n)
        }
        if tabs > spaces || (tabs == 0 && spaces == 0 && ["go", "makefile"].contains(language.id)) { return "\t" }
        if spaces == 0 { return language.isCode ? "    " : "\t" }
        if common >= 4 || common == 2 { return String(repeating: " ", count: min(common, 4)) }
        return String(repeating: " ", count: smallest >= 4 ? 4 : max(2, smallest))
    }
}

// MARK: - Line numbers

final class LineNumberRuler: NSRulerView {
    weak var codeView: NSTextView?
    /// UTF-16 offsets where lines start; rebuilt when the text changes.
    private var starts: [Int] = [0]
    private var startsValid = false

    init(textView: NSTextView, scrollView: NSScrollView) {
        codeView = textView
        super.init(scrollView: scrollView, orientation: .verticalRuler)
        clientView = textView
        ruleThickness = 40
        identifier = NSUserInterfaceItemIdentifier("DOC42.lineNumbers")
    }

    required init(coder: NSCoder) { fatalError("not supported") }

    override var isFlipped: Bool { true }

    func textDidChange() {
        startsValid = false
        needsDisplay = true
    }

    var lineStarts: [Int] {
        if startsValid { return starts }
        let ns = (codeView?.string ?? "") as NSString
        var result = [0]
        var i = 0
        let n = ns.length
        var buffer = [unichar](repeating: 0, count: 4096)
        while i < n {
            let len = min(4096, n - i)
            ns.getCharacters(&buffer, range: NSRange(location: i, length: len))
            for k in 0..<len where buffer[k] == 10 { result.append(i + k + 1) }
            i += len
        }
        starts = result
        startsValid = true
        updateThickness(lines: result.count)
        return result
    }

    /// The numbers' font: one point smaller than the text, so it follows zoom.
    var numberFont: NSFont {
        NSFont.monospacedDigitSystemFont(ofSize: max(9, ((codeView?.font?.pointSize) ?? 12) - 1), weight: .regular)
    }

    /// Wide enough for the largest line number at the current text size.
    func updateThickness(lines: Int? = nil) {
        let digits = max(3, String(lines ?? (startsValid ? starts.count : 1)).count)
        let digit = ("0" as NSString).size(withAttributes: [.font: numberFont]).width
        let width = ceil(CGFloat(digits) * digit + 18)
        if abs(ruleThickness - width) > 0.5 { ruleThickness = width }
    }

    /// 1-based line of a UTF-16 offset.
    func line(at location: Int) -> Int {
        let s = lineStarts
        var lo = 0, hi = s.count - 1
        while lo < hi {
            let mid = (lo + hi + 1) / 2
            if s[mid] <= location { lo = mid } else { hi = mid - 1 }
        }
        return lo + 1
    }

    override func drawHashMarksAndLabels(in rect: NSRect) {
        NSColor.textBackgroundColor.setFill()
        bounds.fill()
        NSColor.separatorColor.setFill()
        NSRect(x: bounds.maxX - 1, y: rect.minY, width: 1, height: rect.height).fill()
        guard let tv = codeView, let lm = tv.layoutManager, let tc = tv.textContainer, let scroll = scrollView else { return }
        let starts = lineStarts
        let visible = scroll.contentView.bounds
        let glyphs = lm.glyphRange(forBoundingRect: visible, in: tc)
        let chars = lm.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        let font = numberFont
        let current = line(at: tv.selectedRange().location)
        let length = (tv.string as NSString).length
        var index = line(at: chars.location) - 1
        func draw(_ number: Int, y: CGFloat, height: CGFloat) {
            let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: number == current ? NSColor.labelColor : NSColor.tertiaryLabelColor]
            let s = String(number) as NSString
            let size = s.size(withAttributes: attrs)
            let p = convert(NSPoint(x: 0, y: y), from: tv)
            s.draw(at: NSPoint(x: ruleThickness - size.width - 8, y: p.y + (height - size.height) / 2), withAttributes: attrs)
        }
        while index < starts.count, starts[index] <= NSMaxRange(chars) {
            let start = starts[index]
            if start < length {
                let r = lm.lineFragmentRect(forGlyphAt: lm.glyphIndexForCharacter(at: start), effectiveRange: nil)
                draw(index + 1, y: r.minY + tv.textContainerOrigin.y, height: r.height)
            } else if lm.extraLineFragmentTextContainer != nil {
                let r = lm.extraLineFragmentRect
                draw(index + 1, y: r.minY + tv.textContainerOrigin.y, height: r.height)
            }
            index += 1
        }
    }
}
