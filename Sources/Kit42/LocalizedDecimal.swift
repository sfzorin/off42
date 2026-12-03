import Foundation

/// Decimal numbers shown in editable fields (sizes, widths, durations) use the decimal comma or point from the
/// macOS region settings, as native apps do. Digits stay ASCII and there is no grouping, so the apps' field
/// parsers, which accept both "," and ".", read the text back unchanged.
public enum LocalizedDecimal {
    public static var separator: String { Locale.current.decimalSeparator == "," ? "," : "." }

    /// Converts text produced with a "." separator (for example by `String(format:)`) to the region's separator.
    public static func localize(_ text: String) -> String {
        separator == "." ? text : text.replacingOccurrences(of: ".", with: separator)
    }

    public static func string(_ value: Double, fractionDigits: Int) -> String {
        localize(String(format: "%.\(max(0, fractionDigits))f", value))
    }
}
