import Foundation
import Shared

/// Swift mirror of label42::design::LabelDocument (`.lbl42` JSON). Missing keys take the core's defaults, so files
/// written by any LBL42 (macOS, Windows, Linux, web, CLI) open here. Millimetres, origin at the label's top-left.
struct LabelModel: Codable, Equatable {
    var version = 2
    var label: LabelSize
    var elements: [Element] = []
    var data: DataTable?
    var batch = Batch()
    var output = Output()

    static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.outputFormatting = [.prettyPrinted, .sortedKeys]
        return e
    }()

    init(label: LabelSize) { self.label = label }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        version = try c.decodeIfPresent(Int.self, forKey: .version) ?? 1
        label = try c.decode(LabelSize.self, forKey: .label)
        elements = try c.decodeIfPresent([Element].self, forKey: .elements) ?? []
        data = try c.decodeIfPresent(DataTable.self, forKey: .data)
        batch = try c.decodeIfPresent(Batch.self, forKey: .batch) ?? Batch()
        output = try c.decodeIfPresent(Output.self, forKey: .output) ?? Output()
    }

    /// Column names the list offers (empty without a table).
    var headers: [String] { data?.headers ?? [] }

    func element(_ id: String) -> Element? { elements.first { $0.id == id } }

    mutating func update(_ id: String, _ change: (inout Element) -> Void) {
        guard let i = elements.firstIndex(where: { $0.id == id }) else { return }
        change(&elements[i])
    }

    func nextElementID() -> String {
        var n = elements.count + 1
        while elements.contains(where: { $0.id == "e\(n)" }) { n += 1 }
        return "e\(n)"
    }
}

struct LabelSize: Codable, Equatable {
    var width: Double
    var height: Double
    var shape = "rectangle"
    var cornerRadius = 0.0
    /// Artwork may run this far past the edge (0–3 mm); sheets print it into the gaps.
    var bleed = 0.0

    private enum CodingKeys: String, CodingKey { case width, height, shape, cornerRadius, bleed }

    init(width: Double, height: Double, shape: String = "rectangle") {
        self.width = width; self.height = height; self.shape = shape
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        width = try c.decode(Double.self, forKey: .width)
        height = try c.decode(Double.self, forKey: .height)
        shape = try c.decodeIfPresent(String.self, forKey: .shape) ?? "rectangle"
        cornerRadius = try c.decodeIfPresent(Double.self, forKey: .cornerRadius) ?? 0
        bleed = try c.decodeIfPresent(Double.self, forKey: .bleed) ?? 0
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(width, forKey: .width); try c.encode(height, forKey: .height)
        try c.encode(shape, forKey: .shape); try c.encode(cornerRadius, forKey: .cornerRadius)
        if bleed != 0 { try c.encode(bleed, forKey: .bleed) }
    }
}

// MARK: - Graphics (label42::design::Style)

struct GradientStop: Codable, Equatable {
    var offset: Double
    var color: String
}

/// How a shape, text or code is filled.
enum Brush: Codable, Equatable {
    case none
    case solid(String)
    /// `angle` 0 runs left → right, 90 top → bottom.
    case linear(stops: [GradientStop], angle: Double)
    case radial(stops: [GradientStop])
    /// dots, stripes, grid, checks or waves.
    case pattern(pattern: String, color: String, background: String?, size: Double, angle: Double)

    private enum Keys: String, CodingKey { case type, color, stops, angle, pattern, background, size }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .type) {
        case "none": self = .none
        case "solid": self = .solid(try c.decode(String.self, forKey: .color))
        case "linear": self = .linear(stops: try c.decode([GradientStop].self, forKey: .stops), angle: try c.decodeIfPresent(Double.self, forKey: .angle) ?? 0)
        case "radial": self = .radial(stops: try c.decode([GradientStop].self, forKey: .stops))
        case "pattern":
            self = .pattern(pattern: try c.decode(String.self, forKey: .pattern), color: try c.decode(String.self, forKey: .color),
                            background: try c.decodeIfPresent(String.self, forKey: .background),
                            size: try c.decodeIfPresent(Double.self, forKey: .size) ?? 3, angle: try c.decodeIfPresent(Double.self, forKey: .angle) ?? 0)
        case let other: throw DecodingError.dataCorruptedError(forKey: .type, in: c, debugDescription: "Unknown fill \(other)")
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: Keys.self)
        switch self {
        case .none: try c.encode("none", forKey: .type)
        case .solid(let color): try c.encode("solid", forKey: .type); try c.encode(color, forKey: .color)
        case let .linear(stops, angle): try c.encode("linear", forKey: .type); try c.encode(stops, forKey: .stops); try c.encode(angle, forKey: .angle)
        case .radial(let stops): try c.encode("radial", forKey: .type); try c.encode(stops, forKey: .stops)
        case let .pattern(pattern, color, background, size, angle):
            try c.encode("pattern", forKey: .type); try c.encode(pattern, forKey: .pattern); try c.encode(color, forKey: .color)
            try c.encodeIfPresent(background, forKey: .background); try c.encode(size, forKey: .size); try c.encode(angle, forKey: .angle)
        }
    }

    /// The colour a colour well shows (a gradient's first colour).
    var color: String? {
        switch self {
        case .none: return nil
        case .solid(let c): return c
        case .linear(let stops, _), .radial(let stops): return stops.first?.color
        case .pattern(_, let c, _, _, _): return c
        }
    }
}

struct LineStyle: Codable, Equatable {
    var color = "#000000"
    var width = 0.3
    /// Dash and gap lengths in mm; empty is solid.
    var dash: [Double] = []
    var round = false
    /// A second line this many mm inside (0: single).
    var double = 0.0

    private enum CodingKeys: String, CodingKey { case color, width, dash, round, double }

    init(color: String = "#000000", width: Double = 0.3) { self.color = color; self.width = width }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        color = try c.decodeIfPresent(String.self, forKey: .color) ?? "#000000"
        width = try c.decodeIfPresent(Double.self, forKey: .width) ?? 0.3
        dash = try c.decodeIfPresent([Double].self, forKey: .dash) ?? []
        round = try c.decodeIfPresent(Bool.self, forKey: .round) ?? false
        double = try c.decodeIfPresent(Double.self, forKey: .double) ?? 0
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(color, forKey: .color); try c.encode(width, forKey: .width)
        if !dash.isEmpty { try c.encode(dash, forKey: .dash) }
        if round { try c.encode(true, forKey: .round) }
        if double != 0 { try c.encode(double, forKey: .double) }
    }
}

/// Colours, line and transparency of an element; empty keeps the kind's classic black look.
struct GraphicStyle: Codable, Equatable {
    var fill: Brush?
    var stroke: LineStyle?
    var opacity: Double?
    /// "normal" or "multiply".
    var blend = "normal"

    private enum CodingKeys: String, CodingKey { case fill, stroke, opacity, blend }

    init() {}

    var isPlain: Bool { self == GraphicStyle() }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        fill = try c.decodeIfPresent(Brush.self, forKey: .fill)
        stroke = try c.decodeIfPresent(LineStyle.self, forKey: .stroke)
        opacity = try c.decodeIfPresent(Double.self, forKey: .opacity)
        blend = try c.decodeIfPresent(String.self, forKey: .blend) ?? "normal"
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encodeIfPresent(fill, forKey: .fill)
        try c.encodeIfPresent(stroke, forKey: .stroke)
        try c.encodeIfPresent(opacity, forKey: .opacity)
        if blend != "normal" { try c.encode(blend, forKey: .blend) }
    }
}

struct Element: Codable, Equatable {
    var id: String
    var name = ""
    var x: Double
    var y: Double
    var width: Double
    var height: Double
    /// Degrees clockwise around the box centre.
    var rotation = 0.0
    var locked = false
    var hidden = false
    /// Elements with the same group move and select together.
    var group = ""
    /// Id of a shape whose outline clips this element.
    var clip = ""
    var style = GraphicStyle()
    var kind: Kind

    enum Kind: Equatable {
        case text(TextStyle)
        case code(format: String, content: String, caption: Bool)
        case image(mime: String, data: String)
        case mark(symbol: String)
        case line(stroke: Double)
        case rect(stroke: Double, fill: Bool, radius: Double)
        case ellipse(stroke: Double, fill: Bool)
        case polygon(sides: Int)
        case star(points: Int, inner: Double)
        case scallop(bumps: Int, depth: Double)
        case tag(notch: Double, hole: Double)
        /// Pen drawing: SVG path data in a `view` space stretched to the box.
        case path(d: String, view: [Double])
        case icon(id: String, weight: Double)

        /// Shapes whose outline can clip other elements.
        var isShape: Bool {
            switch self {
            case .rect, .ellipse, .polygon, .star, .scallop, .tag, .path: return true
            default: return false
            }
        }
    }

    struct TextStyle: Equatable {
        var content: String
        var size = 10.0
        var minSize = 6.0
        var bold = false
        var align = "left"
        var valign = "top"
        var wrap = true
        /// Font id from the core's `fonts`; empty is Noto Sans.
        var font = ""
        /// Extra letter space in thousandths of an em.
        var tracking = 0.0
        var lineHeight: Double?
        var caps = false
        /// Radius of curved text in mm (positive arches up, negative curves down, 0 straight).
        var arc = 0.0
    }

    private enum Keys: String, CodingKey {
        case id, name, x, y, width, height, rotation, locked, hidden, type, group, clip, style
        case content, size, minSize, bold, align, valign, wrap, format, caption, mime, data, symbol, stroke, fill, radius
        case font, tracking, lineHeight, caps, arc, sides, points, inner, bumps, depth, notch, hole, d, view, icon, weight
    }

    init(id: String, name: String = "", x: Double, y: Double, width: Double, height: Double, kind: Kind) {
        self.id = id; self.name = name; self.x = x; self.y = y; self.width = width; self.height = height; self.kind = kind
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? ""
        x = try c.decode(Double.self, forKey: .x)
        y = try c.decode(Double.self, forKey: .y)
        width = try c.decode(Double.self, forKey: .width)
        height = try c.decode(Double.self, forKey: .height)
        rotation = try c.decodeIfPresent(Double.self, forKey: .rotation) ?? 0
        locked = try c.decodeIfPresent(Bool.self, forKey: .locked) ?? false
        hidden = try c.decodeIfPresent(Bool.self, forKey: .hidden) ?? false
        group = try c.decodeIfPresent(String.self, forKey: .group) ?? ""
        clip = try c.decodeIfPresent(String.self, forKey: .clip) ?? ""
        style = try c.decodeIfPresent(GraphicStyle.self, forKey: .style) ?? GraphicStyle()
        let stroke = try c.decodeIfPresent(Double.self, forKey: .stroke) ?? 0.3
        let fill = try c.decodeIfPresent(Bool.self, forKey: .fill) ?? false
        switch try c.decode(String.self, forKey: .type) {
        case "text":
            kind = .text(TextStyle(content: try c.decode(String.self, forKey: .content),
                                   size: try c.decodeIfPresent(Double.self, forKey: .size) ?? 10,
                                   minSize: try c.decodeIfPresent(Double.self, forKey: .minSize) ?? 6,
                                   bold: try c.decodeIfPresent(Bool.self, forKey: .bold) ?? false,
                                   align: try c.decodeIfPresent(String.self, forKey: .align) ?? "left",
                                   valign: try c.decodeIfPresent(String.self, forKey: .valign) ?? "top",
                                   wrap: try c.decodeIfPresent(Bool.self, forKey: .wrap) ?? true,
                                   font: try c.decodeIfPresent(String.self, forKey: .font) ?? "",
                                   tracking: try c.decodeIfPresent(Double.self, forKey: .tracking) ?? 0,
                                   lineHeight: try c.decodeIfPresent(Double.self, forKey: .lineHeight),
                                   caps: try c.decodeIfPresent(Bool.self, forKey: .caps) ?? false,
                                   arc: try c.decodeIfPresent(Double.self, forKey: .arc) ?? 0))
        case "code":
            kind = .code(format: try c.decode(String.self, forKey: .format), content: try c.decode(String.self, forKey: .content),
                         caption: try c.decodeIfPresent(Bool.self, forKey: .caption) ?? true)
        case "image": kind = .image(mime: try c.decode(String.self, forKey: .mime), data: try c.decode(String.self, forKey: .data))
        case "mark": kind = .mark(symbol: try c.decode(String.self, forKey: .symbol))
        case "line": kind = .line(stroke: stroke)
        case "rect": kind = .rect(stroke: stroke, fill: fill, radius: try c.decodeIfPresent(Double.self, forKey: .radius) ?? 0)
        case "ellipse": kind = .ellipse(stroke: stroke, fill: fill)
        case "polygon": kind = .polygon(sides: try c.decodeIfPresent(Int.self, forKey: .sides) ?? 6)
        case "star": kind = .star(points: try c.decodeIfPresent(Int.self, forKey: .points) ?? 5, inner: try c.decodeIfPresent(Double.self, forKey: .inner) ?? 0.5)
        case "scallop": kind = .scallop(bumps: try c.decodeIfPresent(Int.self, forKey: .bumps) ?? 20, depth: try c.decodeIfPresent(Double.self, forKey: .depth) ?? 0.1)
        case "tag": kind = .tag(notch: try c.decodeIfPresent(Double.self, forKey: .notch) ?? 4, hole: try c.decodeIfPresent(Double.self, forKey: .hole) ?? 0)
        case "path": kind = .path(d: try c.decode(String.self, forKey: .d), view: try c.decode([Double].self, forKey: .view))
        case "icon": kind = .icon(id: try c.decode(String.self, forKey: .icon), weight: try c.decodeIfPresent(Double.self, forKey: .weight) ?? 2)
        case let other: throw DecodingError.dataCorruptedError(forKey: .type, in: c, debugDescription: "Unknown element \(other)")
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: Keys.self)
        try c.encode(id, forKey: .id)
        if !name.isEmpty { try c.encode(name, forKey: .name) }
        try c.encode(x, forKey: .x); try c.encode(y, forKey: .y)
        try c.encode(width, forKey: .width); try c.encode(height, forKey: .height)
        try c.encode(rotation, forKey: .rotation)
        if locked { try c.encode(true, forKey: .locked) }
        if hidden { try c.encode(true, forKey: .hidden) }
        if !group.isEmpty { try c.encode(group, forKey: .group) }
        if !clip.isEmpty { try c.encode(clip, forKey: .clip) }
        if !style.isPlain { try c.encode(style, forKey: .style) }
        switch kind {
        case .text(let t):
            try c.encode("text", forKey: .type)
            try c.encode(t.content, forKey: .content); try c.encode(t.size, forKey: .size); try c.encode(t.minSize, forKey: .minSize)
            if t.bold { try c.encode(true, forKey: .bold) }
            try c.encode(t.align, forKey: .align); try c.encode(t.valign, forKey: .valign); try c.encode(t.wrap, forKey: .wrap)
            if !t.font.isEmpty { try c.encode(t.font, forKey: .font) }
            if t.tracking != 0 { try c.encode(t.tracking, forKey: .tracking) }
            try c.encodeIfPresent(t.lineHeight, forKey: .lineHeight)
            if t.caps { try c.encode(true, forKey: .caps) }
            if t.arc != 0 { try c.encode(t.arc, forKey: .arc) }
        case let .code(format, content, caption):
            try c.encode("code", forKey: .type)
            try c.encode(format, forKey: .format); try c.encode(content, forKey: .content); try c.encode(caption, forKey: .caption)
        case let .image(mime, data):
            try c.encode("image", forKey: .type); try c.encode(mime, forKey: .mime); try c.encode(data, forKey: .data)
        case .mark(let symbol):
            try c.encode("mark", forKey: .type); try c.encode(symbol, forKey: .symbol)
        case .line(let stroke):
            try c.encode("line", forKey: .type); try c.encode(stroke, forKey: .stroke)
        case let .rect(stroke, fill, radius):
            try c.encode("rect", forKey: .type); try c.encode(stroke, forKey: .stroke); try c.encode(fill, forKey: .fill); try c.encode(radius, forKey: .radius)
        case let .ellipse(stroke, fill):
            try c.encode("ellipse", forKey: .type); try c.encode(stroke, forKey: .stroke); try c.encode(fill, forKey: .fill)
        case .polygon(let sides):
            try c.encode("polygon", forKey: .type); try c.encode(sides, forKey: .sides)
        case let .star(points, inner):
            try c.encode("star", forKey: .type); try c.encode(points, forKey: .points); try c.encode(inner, forKey: .inner)
        case let .scallop(bumps, depth):
            try c.encode("scallop", forKey: .type); try c.encode(bumps, forKey: .bumps); try c.encode(depth, forKey: .depth)
        case let .tag(notch, hole):
            try c.encode("tag", forKey: .type); try c.encode(notch, forKey: .notch); try c.encode(hole, forKey: .hole)
        case let .path(d, view):
            try c.encode("path", forKey: .type); try c.encode(d, forKey: .d); try c.encode(view, forKey: .view)
        case let .icon(id, weight):
            try c.encode("icon", forKey: .type); try c.encode(id, forKey: .icon); try c.encode(weight, forKey: .weight)
        }
    }

    /// The template text of text and code elements.
    var content: String? {
        get {
            switch kind {
            case .text(let t): return t.content
            case .code(_, let content, _): return content
            default: return nil
            }
        }
        set {
            guard let newValue else { return }
            switch kind {
            case .text(var t): t.content = newValue; kind = .text(t)
            case let .code(format, _, caption): kind = .code(format: format, content: newValue, caption: caption)
            default: break
            }
        }
    }

    /// Short name for lists and problems.
    var title: String {
        if !name.isEmpty { return name }
        switch kind {
        case .text(let t): return t.content.isEmpty ? L("Text") : t.content
        case .code(let format, _, _): return CodeFormat.name(format)
        case .image: return L("Picture")
        case .mark: return L("Mark")
        case .line: return L("Line")
        case .rect: return L("Frame")
        case .ellipse: return L("Ellipse")
        case .polygon: return L("Polygon")
        case .star: return L("Star")
        case .scallop: return L("Wavy shape")
        case .tag: return L("Tag")
        case .path: return L("Drawing")
        case .icon: return L("Icon")
        }
    }
}

struct DataTable: Codable, Equatable {
    var headers: [String]
    var rows: [[String]]
    var rowNumbers: [Int] = []
    var source = ""

    init(headers: [String], rows: [[String]], rowNumbers: [Int] = [], source: String = "") {
        self.headers = headers; self.rows = rows; self.rowNumbers = rowNumbers; self.source = source
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        headers = try c.decode([String].self, forKey: .headers)
        rows = try c.decode([[String]].self, forKey: .rows)
        rowNumbers = try c.decodeIfPresent([Int].self, forKey: .rowNumbers) ?? []
        source = try c.decodeIfPresent(String.self, forKey: .source) ?? ""
    }
}

struct Batch: Codable, Equatable {
    var mode = "same"
    var fillSheet = true
    var copies = 1
    var copiesColumn: String?
    var rows = ""
    var count = 10
    var serial = Serial()

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        mode = try c.decodeIfPresent(String.self, forKey: .mode) ?? "same"
        fillSheet = try c.decodeIfPresent(Bool.self, forKey: .fillSheet) ?? true
        copies = try c.decodeIfPresent(Int.self, forKey: .copies) ?? 1
        copiesColumn = try c.decodeIfPresent(String.self, forKey: .copiesColumn)
        rows = try c.decodeIfPresent(String.self, forKey: .rows) ?? ""
        count = try c.decodeIfPresent(Int.self, forKey: .count) ?? 10
        serial = try c.decodeIfPresent(Serial.self, forKey: .serial) ?? Serial()
    }
}

struct Serial: Codable, Equatable {
    var prefix = ""
    var start = 1
    var step = 1
    var digits = 0
    var suffix = ""
    var perCopy = false

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        prefix = try c.decodeIfPresent(String.self, forKey: .prefix) ?? ""
        start = try c.decodeIfPresent(Int.self, forKey: .start) ?? 1
        step = try c.decodeIfPresent(Int.self, forKey: .step) ?? 1
        digits = try c.decodeIfPresent(Int.self, forKey: .digits) ?? 0
        suffix = try c.decodeIfPresent(String.self, forKey: .suffix) ?? ""
        perCopy = try c.decodeIfPresent(Bool.self, forKey: .perCopy) ?? false
    }
}

struct Calibration: Codable, Equatable {
    var offsetX = 0.0
    var offsetY = 0.0
    var scaleX = 1.0
    var scaleY = 1.0

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        offsetX = try c.decodeIfPresent(Double.self, forKey: .offsetX) ?? 0
        offsetY = try c.decodeIfPresent(Double.self, forKey: .offsetY) ?? 0
        scaleX = try c.decodeIfPresent(Double.self, forKey: .scaleX) ?? 1
        scaleY = try c.decodeIfPresent(Double.self, forKey: .scaleY) ?? 1
    }
}

struct CustomSheet: Codable, Equatable {
    var gapX = 0.0
    var gapY = 0.0
}

struct Output: Codable, Equatable {
    var target = "sheet"
    var stock = "custom"
    var custom: CustomSheet?
    var used: [Int] = []
    var calibration = Calibration()
    var printer = "zebra-zd421-203"
    var rollGap = 3.0
    var media = ""
    /// Shade colours with dots on black-only label printers.
    var dither = false

    private enum CodingKeys: String, CodingKey { case target, stock, custom, used, calibration, printer, rollGap, media, dither }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        target = try c.decodeIfPresent(String.self, forKey: .target) ?? "sheet"
        stock = try c.decodeIfPresent(String.self, forKey: .stock) ?? "custom"
        custom = try c.decodeIfPresent(CustomSheet.self, forKey: .custom)
        used = try c.decodeIfPresent([Int].self, forKey: .used) ?? []
        calibration = try c.decodeIfPresent(Calibration.self, forKey: .calibration) ?? Calibration()
        printer = try c.decodeIfPresent(String.self, forKey: .printer) ?? "zebra-zd421-203"
        rollGap = try c.decodeIfPresent(Double.self, forKey: .rollGap) ?? 3
        media = try c.decodeIfPresent(String.self, forKey: .media) ?? ""
        dither = try c.decodeIfPresent(Bool.self, forKey: .dither) ?? false
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(target, forKey: .target); try c.encode(stock, forKey: .stock)
        try c.encodeIfPresent(custom, forKey: .custom)
        if !used.isEmpty { try c.encode(used, forKey: .used) }
        try c.encode(calibration, forKey: .calibration); try c.encode(printer, forKey: .printer)
        try c.encode(rollGap, forKey: .rollGap)
        if !media.isEmpty { try c.encode(media, forKey: .media) }
        if dither { try c.encode(true, forKey: .dither) }
    }
}

/// Code symbologies the core supports (label42::Format ids).
enum CodeFormat {
    static let all: [(id: String, name: String)] = [
        ("qr", "QR"), ("dataMatrix", "Data Matrix"), ("dataMatrixRect", "Data Matrix (rectangular)"), ("code128", "Code 128"),
        ("gs1-128", "GS1-128"), ("ean13", "EAN-13"), ("upcA", "UPC-A"), ("code39", "Code 39"), ("itf", "ITF"),
        ("pdf417", "PDF417"), ("aztec", "Aztec"),
    ]
    static func name(_ id: String) -> String { all.first { $0.id == id }?.name ?? id }
}
